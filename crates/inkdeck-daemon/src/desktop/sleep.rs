//! Notices when the computer wakes up. The tablet loses power during sleep and comes back in
//! firmware mode, so it has to be set up again even if it never seemed to disconnect.

use zbus::blocking::{Connection, Proxy};

use crate::link::{Message, Sender};

pub fn watch(sender: &Sender) -> zbus::Result<()> {
    let connection = Connection::system()?;
    let login = Proxy::new(
        &connection,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )?;
    for signal in login.receive_signal("PrepareForSleep")? {
        let going_to_sleep: bool = signal.body().deserialize()?;
        if !going_to_sleep {
            sender.send(Message::Resumed);
        }
    }
    Ok(())
}
