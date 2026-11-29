//! `inkdeckctl` controls the running driver.

use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use inkdeck_core::config::{Document, Profile};
use inkdeck_ipc::client::Client;
use inkdeck_ipc::{DeviceStatus, Request, Response};
use toml::{Table, Value};

#[derive(Parser)]
#[command(name = "inkdeckctl", version, about = "Control the Inkdeck driver")]
struct Args {
    /// Use this socket instead of $XDG_RUNTIME_DIR/inkdeck.sock.
    #[arg(long, value_name = "FILE")]
    socket: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the state of the tablet and the current profile.
    Status,
    /// Manage profiles.
    #[command(subcommand)]
    Profile(ProfileCommand),
    /// Change one value of the current profile, for example: set pen.smoothing 0.3
    Set {
        /// Dotted path, as in the profile's file.
        path: String,
        /// A TOML value, for example 0.3, true or '{ action = "key", combo = "ctrl+z" }'.
        /// Anything else is used as text.
        value: String,
    },
    /// Print events as JSON, one per line.
    Monitor {
        /// Include pen and raw report events.
        #[arg(long)]
        live: bool,
    },
    /// Control how the driver uses the tablet.
    #[command(subcommand)]
    Device(DeviceCommand),
}

#[derive(Subcommand)]
enum ProfileCommand {
    List,
    /// Print a profile as TOML.
    Show {
        id: String,
    },
    Activate {
        id: String,
    },
    /// Save a profile to a file.
    Export {
        id: String,
        file: PathBuf,
    },
    /// Add a profile from a file, or replace the one with that ID.
    Import {
        id: String,
        file: PathBuf,
    },
    Delete {
        id: String,
    },
}

#[derive(Subcommand)]
enum DeviceCommand {
    /// Set the tablet up again.
    Reconnect,
    /// Give the tablet back to the kernel's own driver.
    Release,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let socket = args.socket.or_else(inkdeck_ipc::socket_path);
    let mut client = Client::connect(&socket.context("XDG_RUNTIME_DIR is not set")?)?;
    match args.command {
        Command::Status => status(&mut client),
        Command::Profile(command) => profile(&mut client, command),
        Command::Set { path, value } => set(&mut client, &path, &value),
        Command::Monitor { live } => monitor(client, live),
        Command::Device(DeviceCommand::Reconnect) => done(&mut client, Request::ReconnectDevice),
        Command::Device(DeviceCommand::Release) => done(&mut client, Request::ReleaseDevice),
    }
}

fn status(client: &mut Client) -> Result<()> {
    let Response::State { state } = client.request(Request::GetState)? else {
        bail!(UNEXPECTED);
    };
    let tablet = match state.device {
        DeviceStatus::Connected { firmware } => format!("connected ({firmware})"),
        DeviceStatus::Disconnected => "not connected".into(),
        DeviceStatus::Released => "released to the kernel's driver".into(),
        DeviceStatus::Replaying => "replaying a capture".into(),
        DeviceStatus::Failed { message } => format!("not working: {message}"),
    };
    println!("Tablet:      {tablet}");
    println!("Profile:     {}", state.current_profile);
    println!(
        "Focused app: {}",
        state.focused_app.as_deref().unwrap_or("unknown")
    );
    Ok(())
}

fn profile(client: &mut Client, command: ProfileCommand) -> Result<()> {
    match command {
        ProfileCommand::List => {
            let current = current_profile(client)?;
            let Response::Profiles { profiles } = client.request(Request::ListProfiles)? else {
                bail!(UNEXPECTED);
            };
            for profile in profiles {
                let mark = if profile.id == current { '*' } else { ' ' };
                println!("{mark} {:<20} {}", profile.id, profile.name);
            }
            Ok(())
        }
        ProfileCommand::Show { id } => {
            print!("{}", to_toml(get(client, &id)?)?);
            Ok(())
        }
        ProfileCommand::Activate { id } => done(client, Request::ActivateProfile { id }),
        ProfileCommand::Export { id, file } => {
            let text = to_toml(get(client, &id)?)?;
            fs::write(&file, text).with_context(|| format!("cannot write {}", file.display()))
        }
        ProfileCommand::Import { id, file } => {
            let text = fs::read_to_string(&file)
                .with_context(|| format!("cannot read {}", file.display()))?;
            let profile = Box::new(Document::<Profile>::parse(&text)?.value);
            done(client, Request::SetProfile { id, profile })
        }
        ProfileCommand::Delete { id } => done(client, Request::DeleteProfile { id }),
    }
}

fn set(client: &mut Client, path: &str, value: &str) -> Result<()> {
    let id = current_profile(client)?;
    let mut table: Table = to_toml(get(client, &id)?)?.parse()?;
    set_path(&mut table, path, parse_value(value))?;
    let text = toml::to_string(&table)?;
    let profile = Box::new(Document::<Profile>::parse(&text)?.value);
    // Unknown keys are ignored when a profile is read, so a misspelled path would otherwise
    // look like it worked.
    let saved: Table = to_toml(profile.clone())?.parse()?;
    if lookup(&saved, path).is_none() {
        bail!("there is no setting `{path}`");
    }
    done(client, Request::SetProfile { id, profile })
}

fn parse_value(text: &str) -> Value {
    let parsed: Option<Value> = format!("value = {text}")
        .parse::<Table>()
        .ok()
        .and_then(|mut t| t.remove("value"));
    parsed.unwrap_or_else(|| Value::String(text.to_owned()))
}

fn set_path(table: &mut Table, path: &str, value: Value) -> Result<()> {
    match path.split_once('.') {
        None => {
            table.insert(path.to_owned(), value);
            Ok(())
        }
        Some((first, rest)) => {
            let entry = table
                .entry(first)
                .or_insert_with(|| Value::Table(Table::new()));
            let table = entry.as_table_mut();
            set_path(
                table.with_context(|| format!("`{first}` is not a table"))?,
                rest,
                value,
            )
        }
    }
}

fn lookup<'a>(table: &'a Table, path: &str) -> Option<&'a Value> {
    match path.split_once('.') {
        None => table.get(path),
        Some((first, rest)) => lookup(table.get(first)?.as_table()?, rest),
    }
}

fn monitor(client: Client, live: bool) -> Result<()> {
    let mut stdout = io::stdout().lock();
    for event in client.subscribe(live)? {
        let line = serde_json::to_string(&event)?;
        match writeln!(stdout, "{line}") {
            // For example, when piped into `head`.
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
            result => result?,
        }
    }
    bail!("the Inkdeck service stopped")
}

fn current_profile(client: &mut Client) -> Result<String> {
    match client.request(Request::GetState)? {
        Response::State { state } => Ok(state.current_profile),
        _ => bail!(UNEXPECTED),
    }
}

fn get(client: &mut Client, id: &str) -> Result<Box<Profile>> {
    match client.request(Request::GetProfile { id: id.to_owned() })? {
        Response::Profile { profile } => Ok(profile),
        _ => bail!(UNEXPECTED),
    }
}

fn to_toml(profile: Box<Profile>) -> Result<String> {
    Ok(Document::new(*profile).to_toml()?)
}

fn done(client: &mut Client, request: Request) -> Result<()> {
    client.request(request)?;
    Ok(())
}

const UNEXPECTED: &str = "the Inkdeck service sent an unexpected reply";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_toml_or_else_text() {
        assert_eq!(parse_value("0.5"), Value::Float(0.5));
        assert_eq!(parse_value("true"), Value::Boolean(true));
        assert_eq!(parse_value("relative"), Value::String("relative".into()));
        assert!(parse_value("{ action = \"disabled\" }").is_table());
    }

    #[test]
    fn paths_reach_into_tables_and_create_them() {
        let mut table: Table = "name = \"x\"\n[pen]\nsmoothing = 0.0".parse().unwrap();
        set_path(&mut table, "pen.smoothing", Value::Float(0.5)).unwrap();
        set_path(&mut table, "keys.key1", Value::Boolean(true)).unwrap();
        assert_eq!(lookup(&table, "pen.smoothing"), Some(&Value::Float(0.5)));
        assert_eq!(lookup(&table, "keys.key1"), Some(&Value::Boolean(true)));
        assert!(set_path(&mut table, "name.x", Value::Boolean(true)).is_err());
        assert_eq!(lookup(&table, "name.x"), None);
    }
}
