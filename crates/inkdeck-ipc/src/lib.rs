//! Messages between the daemon and its clients.
//!
//! Each message is one line of JSON. A client sends [`ClientMessage`]s, the first of which must
//! be [`Request::Hello`]. The daemon answers each with a [`ServerMessage::Reply`] that carries
//! the same ID, and sends [`ServerMessage::Event`]s once the client has subscribed.

pub mod client;

use std::path::PathBuf;

use inkdeck_core::config::{Profile, Settings};
use inkdeck_core::geometry::Rect;
use serde::{Deserialize, Serialize};

/// Changes whenever a message changes in a way that breaks older clients.
pub const PROTOCOL_VERSION: u32 = 1;

/// Longest line either side accepts. The largest real message, a full profile, is far smaller.
pub const MAX_LINE: usize = 1024 * 1024;

/// `$XDG_RUNTIME_DIR/inkdeck.sock`, or `None` outside a login session.
pub fn socket_path() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|dir| !dir.is_empty())?;
    Some(PathBuf::from(dir).join("inkdeck.sock"))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientMessage {
    pub id: u64,
    pub request: Request,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum Request {
    Hello {
        version: u32,
    },
    GetState,
    ListProfiles,
    GetProfile {
        id: String,
    },
    /// Validates and saves a profile, and applies it if it is the current one.
    SetProfile {
        id: String,
        profile: Box<Profile>,
    },
    /// Applies a profile without saving it, until this client sends [`Request::EndPreview`],
    /// saves or activates a profile, or disconnects.
    PreviewProfile {
        profile: Box<Profile>,
    },
    EndPreview,
    ActivateProfile {
        id: String,
    },
    DeleteProfile {
        id: String,
    },
    GetSettings,
    SetSettings {
        settings: Settings,
    },
    ListOutputs,
    /// Starts events. Pen and raw report events are only sent if `live` is set.
    Subscribe {
        live: bool,
    },
    /// Restores firmware mode and leaves the tablet alone until [`Request::ReconnectDevice`].
    ReleaseDevice,
    ReconnectDevice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Done,
    Hello { version: u32, daemon: String },
    State { state: State },
    Profiles { profiles: Vec<ProfileEntry> },
    Profile { profile: Box<Profile> },
    Settings { settings: Settings },
    Outputs { outputs: Vec<OutputInfo> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerMessage {
    Reply {
        id: u64,
        #[serde(flatten)]
        result: ReplyResult,
    },
    Event {
        event: Event,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyResult {
    Ok(Response),
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Device {
        device: DeviceStatus,
    },
    /// The profile in use changed, or its contents did.
    ProfileChanged {
        id: String,
    },
    /// Profiles were added, removed or renamed.
    ProfilesChanged,
    SettingsChanged,
    OutputsChanged,
    /// A control was pressed or released.
    Control {
        id: String,
        pressed: bool,
    },
    Strip {
        position: Option<u8>,
    },
    Pen {
        pen: PenEvent,
    },
    /// A raw report, in hexadecimal.
    Raw {
        data: String,
    },
    ReportRate {
        per_second: u32,
    },
    /// A problem to show to the user, such as a config file that could not be loaded.
    Warning {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub device: DeviceStatus,
    /// The profile in use, which an app rule may have chosen.
    pub current_profile: String,
    pub focused_app: Option<String>,
    /// Apps that have had focus since the daemon started, for choosing app rules.
    pub seen_apps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeviceStatus {
    #[default]
    Disconnected,
    Connected {
        firmware: String,
    },
    /// Released on request.
    Released,
    /// Playing back a capture rather than using the tablet.
    Replaying,
    Failed {
        message: String,
    },
}

/// One pen report before and after processing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PenEvent {
    /// Position on the tablet before rotation, 0.0–1.0.
    pub x: f64,
    pub y: f64,
    pub raw_pressure: f64,
    /// Pressure after the curve. Zero unless the tip is drawing.
    pub pressure: f64,
    pub tilt_x: i8,
    pub tilt_y: i8,
    pub in_range: bool,
    pub touching: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputInfo {
    /// Connector name, such as `HDMI-A-1`.
    pub name: String,
    /// Position and size in the compositor's logical pixels.
    pub rect: Rect,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<T>(value: &T)
    where
        T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug,
    {
        let json = serde_json::to_string(value).unwrap();
        assert!(!json.contains('\n'));
        assert_eq!(&serde_json::from_str::<T>(&json).unwrap(), value, "{json}");
    }

    #[test]
    fn messages_round_trip() {
        let profile = Box::new(Profile::starter());
        for request in [
            Request::GetState,
            Request::SetProfile {
                id: "a".into(),
                profile: profile.clone(),
            },
            Request::SetSettings {
                settings: Settings::default(),
            },
        ] {
            round_trip(&ClientMessage { id: 7, request });
        }
        for result in [
            ReplyResult::Ok(Response::Done),
            ReplyResult::Ok(Response::Profile { profile }),
            ReplyResult::Error("no".into()),
        ] {
            round_trip(&ServerMessage::Reply { id: 7, result });
        }
        round_trip(&ServerMessage::Event {
            event: Event::Strip { position: None },
        });
        let device = DeviceStatus::Failed {
            message: "x".into(),
        };
        round_trip(&ServerMessage::Event {
            event: Event::Device { device },
        });
    }

    #[test]
    fn requests_are_easy_to_write_by_hand() {
        let json = r#"{"id":1,"request":{"method":"activate_profile","id":"krita"}}"#;
        let message: ClientMessage = serde_json::from_str(json).unwrap();
        assert_eq!(
            message.request,
            Request::ActivateProfile { id: "krita".into() }
        );
    }
}
