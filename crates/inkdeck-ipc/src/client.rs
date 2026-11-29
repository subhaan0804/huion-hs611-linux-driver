//! A blocking client for the command-line tool and the settings app.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use crate::{
    ClientMessage, Event, MAX_LINE, PROTOCOL_VERSION, ReplyResult, Request, Response, ServerMessage,
};

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("the Inkdeck service is not running ({0})")]
    Unavailable(#[source] io::Error),
    #[error("lost the connection to the Inkdeck service: {0}")]
    Io(#[from] io::Error),
    #[error("the Inkdeck service sent an unexpected message: {0}")]
    Protocol(String),
    /// The daemon refused the request.
    #[error("{0}")]
    Refused(String),
}

const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// Sends requests one at a time and waits for each reply. Use a second connection, turned into
/// [`Events`], to receive events.
pub struct Client {
    reader: BufReader<UnixStream>,
    next_id: u64,
}

impl Client {
    pub fn connect(path: &Path) -> Result<Self, ClientError> {
        let stream = UnixStream::connect(path).map_err(ClientError::Unavailable)?;
        stream.set_read_timeout(Some(REPLY_TIMEOUT))?;
        stream.set_write_timeout(Some(REPLY_TIMEOUT))?;
        let mut client = Self {
            reader: BufReader::new(stream),
            next_id: 1,
        };
        client.request(Request::Hello {
            version: PROTOCOL_VERSION,
        })?;
        Ok(client)
    }

    pub fn request(&mut self, request: Request) -> Result<Response, ClientError> {
        let id = self.next_id;
        self.next_id += 1;
        let mut line = serde_json::to_string(&ClientMessage { id, request })
            .map_err(|e| ClientError::Protocol(e.to_string()))?;
        line.push('\n');
        self.reader.get_mut().write_all(line.as_bytes())?;
        loop {
            match read_message(&mut self.reader)? {
                ServerMessage::Reply { id: reply, result } if reply == id => {
                    return match result {
                        ReplyResult::Ok(response) => Ok(response),
                        ReplyResult::Error(message) => Err(ClientError::Refused(message)),
                    };
                }
                // A late reply to a request that timed out.
                ServerMessage::Reply { .. } | ServerMessage::Event { .. } => {}
            }
        }
    }

    /// Subscribes and turns this connection into a stream of events.
    pub fn subscribe(mut self, live: bool) -> Result<Events, ClientError> {
        self.request(Request::Subscribe { live })?;
        self.reader.get_ref().set_read_timeout(None)?;
        Ok(Events {
            reader: self.reader,
        })
    }
}

/// Blocks until each event arrives, and ends when the connection is lost.
pub struct Events {
    reader: BufReader<UnixStream>,
}

impl Events {
    /// A handle to the same connection. Shutting it down ends the iteration from another thread.
    pub fn handle(&self) -> io::Result<UnixStream> {
        self.reader.get_ref().try_clone()
    }
}

impl Iterator for Events {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        loop {
            match read_message(&mut self.reader) {
                Ok(ServerMessage::Event { event }) => return Some(event),
                Ok(ServerMessage::Reply { .. }) => {}
                Err(_) => return None,
            }
        }
    }
}

fn read_message(reader: &mut BufReader<UnixStream>) -> Result<ServerMessage, ClientError> {
    let mut line = String::new();
    reader.by_ref().take(MAX_LINE as u64).read_line(&mut line)?;
    if line.is_empty() {
        return Err(ClientError::Io(io::ErrorKind::UnexpectedEof.into()));
    }
    serde_json::from_str(&line).map_err(|e| ClientError::Protocol(e.to_string()))
}
