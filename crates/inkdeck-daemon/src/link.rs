//! How the threads communicate.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};

use arc_swap::ArcSwap;
use inkdeck_core::device::Limits;
use inkdeck_core::output::Request;
use inkdeck_core::profile::CompiledProfile;
use inkdeck_ipc::{DeviceStatus, Event, OutputInfo};
use rustix::event::{EventfdFlags, eventfd};

/// Wakes a thread that is waiting in `poll`.
#[derive(Debug)]
pub struct Waker(OwnedFd);

impl Waker {
    pub fn new() -> io::Result<Self> {
        Ok(Self(eventfd(
            0,
            EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK,
        )?))
    }

    pub fn wake(&self) {
        // This only fails when the counter is full, and then the thread is already due to wake.
        let _ = rustix::io::write(&self.0, &1u64.to_ne_bytes());
    }

    /// Clears pending wake-ups. Call it before looking at what changed.
    pub fn clear(&self) {
        let _ = rustix::io::read(&self.0, &mut [0u8; 8]);
    }
}

impl AsFd for Waker {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

/// Something the control thread needs to know.
#[derive(Debug)]
pub enum Message {
    DeviceStatus(DeviceStatus),
    /// The limits that the connected tablet reports.
    Limits(Limits),
    /// The virtual pen exists. The value is its kernel name, such as `event12`.
    PenCreated(String),
    Action(Request),
    Event(Event),
    Outputs(Vec<OutputInfo>),
    FocusChanged(String),
    Resumed,
    /// The device thread has ended. Unless the daemon is stopping, this is a fault.
    DeviceThreadEnded,
    Stop,
}

/// Sends messages to the control thread without ever blocking.
#[derive(Debug, Clone)]
pub struct Sender {
    queue: mpsc::Sender<Message>,
    waker: Arc<Waker>,
}

impl Sender {
    pub fn send(&self, message: Message) {
        // This only fails while shutting down, after the control thread has ended.
        if self.queue.send(message).is_ok() {
            self.waker.wake();
        }
    }
}

pub struct Receiver {
    pub queue: mpsc::Receiver<Message>,
    pub waker: Arc<Waker>,
}

pub fn channel() -> io::Result<(Sender, Receiver)> {
    let waker = Arc::new(Waker::new()?);
    let (sender, queue) = mpsc::channel();
    Ok((
        Sender {
            queue: sender,
            waker: Arc::clone(&waker),
        },
        Receiver { queue, waker },
    ))
}

/// What the device thread should be doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Goal {
    Run,
    Release,
    Stop,
}

/// What listening clients need from the device thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Interest {
    None,
    Controls,
    /// Also pen and raw report events.
    Live,
}

/// State written by the control thread and read by the device thread.
pub struct Shared {
    pub profile: ArcSwap<CompiledProfile>,
    goal: AtomicU8,
    interest: AtomicU8,
    /// Changes whenever the tablet has to be set up again.
    session: AtomicU32,
    pub device_waker: Waker,
}

impl Shared {
    pub fn new(profile: Arc<CompiledProfile>) -> io::Result<Self> {
        Ok(Self {
            profile: ArcSwap::new(profile),
            goal: AtomicU8::new(Goal::Run as u8),
            interest: AtomicU8::new(Interest::None as u8),
            session: AtomicU32::new(0),
            device_waker: Waker::new()?,
        })
    }

    pub fn set_profile(&self, profile: Arc<CompiledProfile>) {
        self.profile.store(profile);
        self.device_waker.wake();
    }

    pub fn goal(&self) -> Goal {
        match self.goal.load(Ordering::Acquire) {
            0 => Goal::Run,
            1 => Goal::Release,
            _ => Goal::Stop,
        }
    }

    pub fn set_goal(&self, goal: Goal) {
        self.goal.store(goal as u8, Ordering::Release);
        self.device_waker.wake();
    }

    pub fn interest(&self) -> Interest {
        match self.interest.load(Ordering::Relaxed) {
            0 => Interest::None,
            1 => Interest::Controls,
            _ => Interest::Live,
        }
    }

    pub fn set_interest(&self, interest: Interest) {
        self.interest.store(interest as u8, Ordering::Relaxed);
    }

    pub fn session(&self) -> u32 {
        self.session.load(Ordering::Acquire)
    }

    /// Makes the device thread set the tablet up again.
    pub fn restart_session(&self) {
        self.session.fetch_add(1, Ordering::AcqRel);
        self.set_goal(Goal::Run);
    }
}
