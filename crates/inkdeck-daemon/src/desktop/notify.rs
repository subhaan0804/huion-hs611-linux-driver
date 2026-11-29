//! Short notifications. Each one replaces the one before it.

use std::collections::HashMap;

use tracing::debug;
use zbus::blocking::Connection;
use zbus::zvariant::Value;

const TIMEOUT_MS: i32 = 1500;

#[derive(Default)]
pub struct Notifier {
    last_id: u32,
}

impl Notifier {
    pub fn show(&mut self, connection: &Connection, text: &str) {
        let hints = HashMap::from([("transient", Value::from(true))]);
        let actions: &[&str] = &[];
        let body = (
            "Inkdeck",
            self.last_id,
            "input-tablet",
            text,
            "",
            actions,
            hints,
            TIMEOUT_MS,
        );
        let reply = connection
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &body,
            )
            .and_then(|reply| reply.body().deserialize());
        match reply {
            Ok(id) => self.last_id = id,
            Err(error) => debug!("cannot show a notification: {error}"),
        }
    }
}
