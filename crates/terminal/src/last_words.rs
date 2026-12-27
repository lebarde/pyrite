//! What a program writes just before it ends, kept.
//!
//! When the last program of a pseudo-terminal is gone, reading it fails with `EIO` (on Linux). `alacritty_terminal` 0.26
//! reads into a buffer, waits for the screen when the window is reading it, and reads on meanwhile: an `EIO` then makes
//! it leave with what the buffer holds, which is never shown. Rare on a quiet machine (a few runs in a thousand under
//! load, found by the tests on GitHub's emulated processors), and it is the end of the output that is lost: the result
//! of a command, an error.
//!
//! [`LastWords`] is the pseudo-terminal with that error said as « nothing to read for now »: the buffer goes to the
//! screen, and the end of the program, which the system tells apart (`SIGCHLD`), ends the terminal as before. Not for
//! Windows, whose pipe has no such error.

use std::io::{self, Read};
use std::sync::Arc;

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite, Pty};
use polling::{Event, PollMode, Poller};
use rustix::io::Errno;

/// A pseudo-terminal whose reader never fails because its program ended.
pub(crate) struct LastWords(pub(crate) Pty);

impl Read for LastWords {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.reader().read(buf).map_err(|e| match Errno::from_io_error(&e) {
            Some(Errno::IO) => io::ErrorKind::WouldBlock.into(),
            _ => e,
        })
    }
}

impl EventedReadWrite for LastWords {
    type Reader = LastWords;
    type Writer = <Pty as EventedReadWrite>::Writer;

    /// The trait declares it `unsafe`, so passing it on is too: one of the few the owner allowed (2026-12-27,
    /// `UNSAFE_ALLOWED` in `cargo xtask layers`).
    #[allow(unsafe_code)]
    unsafe fn register(&mut self, poll: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()> {
        // SAFETY: the caller promises that what is registered outlives its registration. It is the inner
        // pseudo-terminal's, which lives as long as this one: it is never taken out nor replaced.
        unsafe { self.0.register(poll, interest, mode) }
    }

    fn reregister(&mut self, poll: &Arc<Poller>, interest: Event, mode: PollMode) -> io::Result<()> {
        self.0.reregister(poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.0.deregister(poll)
    }

    fn reader(&mut self) -> &mut LastWords {
        self
    }

    fn writer(&mut self) -> &mut Self::Writer {
        self.0.writer()
    }
}

impl EventedPty for LastWords {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.0.next_child_event()
    }
}

impl OnResize for LastWords {
    fn on_resize(&mut self, size: WindowSize) {
        self.0.on_resize(size);
    }
}
