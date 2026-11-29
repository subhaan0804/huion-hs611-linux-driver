//! The tray icon.

use inkdeck_core::output::Request;
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, RadioGroup, RadioItem, StandardItem};
use tracing::info;

use super::TrayState;
use crate::link::{Message, Sender};

pub struct TrayIcon {
    sender: Sender,
    handle: Option<Handle<Tray>>,
    /// Set when the desktop has no tray, so that this is only tried once.
    unavailable: bool,
}

impl TrayIcon {
    pub fn new(sender: Sender) -> Self {
        Self {
            sender,
            handle: None,
            unavailable: false,
        }
    }

    pub fn update(&mut self, state: TrayState) {
        if !state.visible {
            if let Some(handle) = self.handle.take() {
                handle.shutdown().wait();
            }
        } else if let Some(handle) = &self.handle {
            handle.update(|tray| tray.state = state);
        } else if !self.unavailable {
            match (Tray {
                state,
                sender: self.sender.clone(),
            })
            .spawn()
            {
                Ok(handle) => self.handle = Some(handle),
                Err(error) => {
                    info!("cannot show a tray icon: {error}");
                    self.unavailable = true;
                }
            }
        }
    }
}

struct Tray {
    state: TrayState,
    sender: Sender,
}

impl Tray {
    fn act(&self, request: Request) {
        self.sender.send(Message::Action(request));
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "inkdeck".into()
    }

    fn title(&self) -> String {
        let status = if self.state.connected {
            "connected"
        } else {
            "not connected"
        };
        format!("Inkdeck: tablet {status}")
    }

    fn icon_name(&self) -> String {
        if self.state.connected {
            "input-tablet"
        } else {
            "input-tablet-symbolic"
        }
        .into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.act(Request::OpenSettings);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let profiles = &self.state.profiles;
        let selected = profiles.iter().position(|p| p.id == self.state.current);
        let options = profiles
            .iter()
            .map(|profile| RadioItem {
                label: profile.name.clone(),
                ..RadioItem::default()
            })
            .collect();
        vec![
            StandardItem {
                label: "Settings…".into(),
                activate: Box::new(|tray: &mut Self| tray.act(Request::OpenSettings)),
                ..StandardItem::default()
            }
            .into(),
            MenuItem::Separator,
            RadioGroup {
                selected: selected.unwrap_or(usize::MAX),
                select: Box::new(|tray: &mut Self, index| {
                    if let Some(profile) = tray.state.profiles.get(index) {
                        tray.act(Request::SwitchProfile(profile.id.as_str().into()));
                    }
                }),
                options,
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self| tray.sender.send(Message::Stop)),
                ..StandardItem::default()
            }
            .into(),
        ]
    }
}
