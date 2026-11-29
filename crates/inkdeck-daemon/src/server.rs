//! Client connections.
//!
//! The control thread runs this without blocking. Each client has a limited queue, and one
//! that does not keep up is disconnected, so it cannot slow anything else down.

use std::fs::{self, File, Permissions, TryLockError};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use inkdeck_ipc::{
    ClientMessage, Event, MAX_LINE, PROTOCOL_VERSION, ReplyResult, Request, Response, ServerMessage,
};
use rustix::event::{PollFd, PollFlags};
use tracing::{debug, warn};

use crate::link::Interest;

const MAX_CLIENTS: usize = 64;
const MAX_QUEUE: usize = 2 * MAX_LINE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientId(u64);

#[derive(Debug)]
pub enum Incoming {
    Request {
        client: ClientId,
        id: u64,
        request: Request,
    },
    Gone(ClientId),
}

pub struct Server {
    listener: UnixListener,
    clients: Vec<Client>,
    next_id: u64,
    path: PathBuf,
    /// Held for as long as the daemon runs, so that only one can.
    _lock: File,
}

struct Client {
    id: ClientId,
    stream: UnixStream,
    input: Vec<u8>,
    output: Vec<u8>,
    greeted: bool,
    interest: Interest,
    closed: bool,
}

impl Server {
    pub fn bind(path: &Path) -> Result<Self> {
        let lock_path = path.with_extension("lock");
        let lock = File::create(&lock_path)
            .with_context(|| format!("cannot create {}", lock_path.display()))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => bail!("Inkdeck is already running"),
            Err(TryLockError::Error(e)) => return Err(e).context("cannot lock the socket"),
        }
        // With the lock held, a socket that already exists was left behind by a crash.
        match fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                return Err(e).context("cannot remove the old socket");
            }
            _ => {}
        }
        let listener = UnixListener::bind(path)
            .with_context(|| format!("cannot listen on {}", path.display()))?;
        fs::set_permissions(path, Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            clients: Vec::new(),
            next_id: 0,
            path: path.to_owned(),
            _lock: lock,
        })
    }

    /// What to wait for. Pass the results to [`Server::service`] in the same order.
    pub fn poll_fds(&self) -> impl Iterator<Item = PollFd<'_>> {
        let clients = self.clients.iter().map(|client| {
            let writing = if client.output.is_empty() {
                PollFlags::empty()
            } else {
                PollFlags::OUT
            };
            PollFd::new(&client.stream, PollFlags::IN | writing)
        });
        std::iter::once(PollFd::new(&self.listener, PollFlags::IN)).chain(clients)
    }

    /// Handles whatever is ready, and returns what the control thread has to act on.
    pub fn service(&mut self, ready: &[PollFlags]) -> Vec<Incoming> {
        let mut incoming = Vec::new();
        let Some((listener, clients)) = ready.split_first() else {
            return incoming;
        };
        for (client, flags) in self.clients.iter_mut().zip(clients) {
            if flags.contains(PollFlags::OUT) {
                client.flush();
            }
            if flags.intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR) {
                client.receive(&mut incoming);
            }
        }
        if !listener.is_empty() {
            self.accept();
        }
        incoming
    }

    fn accept(&mut self) {
        loop {
            let stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(e) => return warn!("cannot accept a client: {e}"),
            };
            if self.clients.len() >= MAX_CLIENTS {
                warn!("too many clients, so refusing another");
                continue;
            }
            if let Err(e) = stream.set_nonblocking(true) {
                warn!("cannot set up a client: {e}");
                continue;
            }
            self.next_id += 1;
            self.clients.push(Client {
                id: ClientId(self.next_id),
                stream,
                input: Vec::new(),
                output: Vec::new(),
                greeted: false,
                interest: Interest::None,
                closed: false,
            });
        }
    }

    pub fn reply(&mut self, client: ClientId, id: u64, result: ReplyResult) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.id == client) {
            client.send(&ServerMessage::Reply { id, result });
        }
    }

    pub fn broadcast(&mut self, event: Event) {
        let needed = match event {
            Event::Pen { .. } | Event::Raw { .. } | Event::ReportRate { .. } => Interest::Live,
            _ => Interest::Controls,
        };
        if self.interest() < needed {
            return;
        }
        let Some(line) = to_line(&ServerMessage::Event { event }) else {
            return;
        };
        for client in self
            .clients
            .iter_mut()
            .filter(|client| client.interest >= needed)
        {
            client.queue(&line);
        }
    }

    /// The most that any client wants to hear about.
    pub fn interest(&self) -> Interest {
        let interests = self
            .clients
            .iter()
            .filter(|c| !c.closed)
            .map(|c| c.interest);
        interests.max().unwrap_or(Interest::None)
    }

    /// Removes clients that disconnected, and returns them.
    pub fn remove_closed(&mut self) -> Vec<Incoming> {
        let closed = self.clients.extract_if(.., |client| client.closed);
        closed.map(|client| Incoming::Gone(client.id)).collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // The lock is still held, so this cannot be another daemon's socket.
        let _ = fs::remove_file(&self.path);
    }
}

impl Client {
    fn receive(&mut self, incoming: &mut Vec<Incoming>) {
        let mut buffer = [0; 16 * 1024];
        // One read per wake-up shares the time fairly. `poll` reports any data left over.
        match self.stream.read(&mut buffer) {
            Ok(0) => self.closed = true,
            Ok(length) => self.input.extend_from_slice(&buffer[..length]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(_) => self.closed = true,
        }
        while let Some(end) = self.input.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.input.drain(..=end).collect();
            if !self.closed {
                self.handle_line(&line, incoming);
            }
        }
        if self.input.len() > MAX_LINE {
            warn!("disconnecting a client that sent an oversized message");
            self.closed = true;
        }
    }

    fn handle_line(&mut self, line: &[u8], incoming: &mut Vec<Incoming>) {
        let ClientMessage { id, request } = match serde_json::from_slice(line) {
            Ok(message) => message,
            Err(error) => {
                // Without a readable ID there is nothing better to reply to.
                let result = ReplyResult::Error(format!("cannot understand the message: {error}"));
                return self.send(&ServerMessage::Reply { id: 0, result });
            }
        };
        let result = match request {
            Request::Hello {
                version: PROTOCOL_VERSION,
            } => {
                self.greeted = true;
                ReplyResult::Ok(Response::Hello {
                    version: PROTOCOL_VERSION,
                    daemon: env!("CARGO_PKG_VERSION").into(),
                })
            }
            Request::Hello { version } => ReplyResult::Error(format!(
                "the Inkdeck service uses protocol {PROTOCOL_VERSION}, but this program uses \
                 {version}. Restart both after updating"
            )),
            _ if !self.greeted => ReplyResult::Error("say `hello` first".into()),
            Request::Subscribe { live } => {
                self.interest = if live {
                    Interest::Live
                } else {
                    Interest::Controls
                };
                ReplyResult::Ok(Response::Done)
            }
            request => {
                return incoming.push(Incoming::Request {
                    client: self.id,
                    id,
                    request,
                });
            }
        };
        self.send(&ServerMessage::Reply { id, result });
    }

    fn send(&mut self, message: &ServerMessage) {
        if let Some(line) = to_line(message) {
            self.queue(&line);
        }
    }

    fn queue(&mut self, line: &[u8]) {
        if self.closed {
            return;
        }
        self.output.extend_from_slice(line);
        self.flush();
        if self.output.len() > MAX_QUEUE {
            debug!("disconnecting a client that is not keeping up");
            self.closed = true;
        }
    }

    fn flush(&mut self) {
        let mut sent = 0;
        while sent < self.output.len() {
            match self.stream.write(&self.output[sent..]) {
                Ok(0) => {
                    self.closed = true;
                    break;
                }
                Ok(length) => sent += length,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => {
                    self.closed = true;
                    break;
                }
            }
        }
        self.output.drain(..sent);
    }
}

fn to_line(message: &ServerMessage) -> Option<Vec<u8>> {
    match serde_json::to_vec(message) {
        Ok(mut line) => {
            line.push(b'\n');
            Some(line)
        }
        Err(error) => {
            warn!("cannot encode a message: {error}");
            None
        }
    }
}
