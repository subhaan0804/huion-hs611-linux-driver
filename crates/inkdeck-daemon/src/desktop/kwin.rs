//! KWin: pen mapping, and which app has focus.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use tracing::{debug, info};
use zbus::blocking::{Connection, Proxy};

use crate::link::{Message, Sender};

const KWIN: &str = "org.kde.KWin";
const SERVICE: &str = "io.github.inkdeck.Daemon";
const OBJECT: &str = "/io/github/inkdeck/Daemon";
const SCRIPT: &str = include_str!("../../../../dist/kwin-script/focus.js");
const SCRIPT_NAME: &str = "inkdeck-focus";

/// KWin needs a moment to notice a new input device.
const ATTEMPTS: u32 = 20;
const ATTEMPT_INTERVAL: Duration = Duration::from_millis(100);

/// Makes the pen's range cover the whole desktop, so the daemon alone decides what the tablet
/// maps to. KWin would otherwise limit it to one monitor.
pub fn configure_pen(connection: &Connection, name: &str) {
    for attempt in 1..=ATTEMPTS {
        match set_map_to_workspace(connection, name) {
            Ok(()) => return debug!("KWin maps {name} to the whole desktop"),
            Err(error) if attempt == ATTEMPTS => info!(
                "cannot set up the pen in KWin, so choose its monitor in the system settings: \
                 {error}"
            ),
            Err(_) => thread::sleep(ATTEMPT_INTERVAL),
        }
    }
}

fn set_map_to_workspace(connection: &Connection, name: &str) -> zbus::Result<()> {
    let path = format!("/org/kde/KWin/InputDevice/{name}");
    let device = Proxy::new(connection, KWIN, path, "org.kde.KWin.InputDevice")?;
    device.set_property("mapToWorkspace", true)?;
    Ok(())
}

/// Receives focus changes from the script.
struct FocusService {
    sender: Sender,
}

#[zbus::interface(name = "io.github.inkdeck.Daemon")]
impl FocusService {
    fn focus_changed(&self, app_id: String) {
        self.sender.send(Message::FocusChanged(app_id));
    }
}

/// A small script in KWin that reports the focused app's ID, and nothing else about it.
pub struct FocusScript(());

impl FocusScript {
    pub fn load(connection: &Connection, sender: Sender) -> Result<Self> {
        connection
            .object_server()
            .at(OBJECT, FocusService { sender })?;
        connection
            .request_name(SERVICE)
            .context("cannot claim the D-Bus name")?;

        // KWin only loads scripts from files.
        let dir = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
        let path = PathBuf::from(dir).join("inkdeck-focus.js");
        std::fs::write(&path, SCRIPT).context("cannot write the KWin script")?;
        let path = path
            .to_str()
            .context("the runtime directory is not valid UTF-8")?;

        let scripting = scripting(connection)?;
        // A previous daemon that crashed may have left its copy loaded.
        let _: bool = scripting.call("unloadScript", &(SCRIPT_NAME,))?;
        let id: i32 = scripting.call("loadScript", &(path, SCRIPT_NAME))?;
        ensure!(id >= 0, "KWin did not load the script");
        let script = Proxy::new(
            connection,
            KWIN,
            format!("/Scripting/Script{id}"),
            "org.kde.kwin.Script",
        )?;
        script
            .call::<_, _, ()>("run", &())
            .context("KWin did not run the script")?;
        Ok(Self(()))
    }

    pub fn unload(self, connection: &Connection) {
        let unload = || -> zbus::Result<bool> {
            scripting(connection)?.call("unloadScript", &(SCRIPT_NAME,))
        };
        if let Err(error) = unload() {
            info!("cannot unload the KWin script: {error}");
        }
    }
}

fn scripting(connection: &Connection) -> zbus::Result<Proxy<'static>> {
    Proxy::new(connection, KWIN, "/Scripting", "org.kde.kwin.Scripting")
}
