//! Keeps source tokens and URL paths out of the logs.
//!
//! Laravel's log lines carry the request's path, and a receiving URL's path is `/in/<token>`, which
//! is enough to send webhooks. A failed alert's error carries its URL, and a Slack or Discord
//! webhook URL is a secret too. The formatter isn't ours to change, so stderr goes through a pipe,
//! and a thread writes each line on with [`telemetry::redact`](crate::telemetry::redact), as traces
//! already are.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd, RawFd};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use laravel::config::logging::{Destination, Logging};

use crate::telemetry;

/// How long exiting waits for the last lines, in case a child process still holds the pipe open.
const DRAIN: Duration = Duration::from_secs(2);

/// Writes stderr through the redaction until it's dropped, then puts stderr back.
#[derive(Debug)]
#[must_use = "stderr goes back to unredacted when the guard is dropped"]
pub struct Guard {
    fd: RawFd,
    original: OwnedFd,
    drained: Receiver<()>,
}

/// Redacts stderr when it isn't a terminal, as under Docker Compose or a process manager. A
/// terminal keeps its colors and prompts. A container started with a TTY still has its output
/// stored, unredacted, so the README only promises stderr without one.
///
/// This starts a thread before Laravel exports `.env` with `set_var`. That's sound because the
/// thread only reads, redacts and writes, and never touches the environment.
pub fn install() -> Option<Guard> {
    if io::IsTerminal::is_terminal(&io::stderr()) {
        return None;
    }
    // SAFETY: stderr stays open for the life of the process.
    match unsafe { redirect(libc::STDERR_FILENO) } {
        Ok(guard) => Some(guard),
        Err(error) => {
            eprintln!("Logs can't be redacted: {error}");
            None
        }
    }
}

/// Warns when a log channel writes somewhere this redaction can't reach.
pub fn warn_unredacted(logging: &Logging) {
    for channel in &logging.channels {
        if channel.destination != Destination::Stderr {
            eprintln!(
                "LOG_CHANNEL={} isn't redacted: source tokens can show in those logs. Use stderr.",
                channel.destination.name()
            );
        }
    }
}

/// Sends what's written to `fd` through the redaction, on to where `fd` pointed before.
///
/// # Safety
///
/// `fd` stays open until the guard is dropped.
pub unsafe fn redirect(fd: RawFd) -> io::Result<Guard> {
    // SAFETY: the caller keeps `fd` open; it's only borrowed for the copy.
    let original = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?;
    // Both ends close on `exec`, so a child process can't keep the thread waiting.
    let (read, write) = io::pipe()?;
    let output = File::from(original.try_clone()?);

    let (done, drained) = mpsc::channel();
    thread::Builder::new().name("redact-logs".into()).spawn(move || {
        forward(read, output);
        let _ = done.send(());
    })?;

    // SAFETY: both are open descriptors. `dup2` closes what `fd` held and points it at the pipe.
    if unsafe { libc::dup2(write.as_raw_fd(), fd) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // `fd` is now the pipe's only write end, so putting it back ends the thread's input.
    drop(write);

    Ok(Guard { fd, original, drained })
}

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: both are open descriptors. This closes the pipe's last write end.
        unsafe { libc::dup2(self.original.as_raw_fd(), self.fd) };
        let _ = self.drained.recv_timeout(DRAIN);
    }
}

/// Writes each line of `input` to `output`, redacted.
pub fn forward(input: impl Read, mut output: impl Write) {
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        match input.read_until(b'\n', &mut line) {
            Ok(0) => return,
            Ok(_) => {
                let text = String::from_utf8_lossy(&line);
                // Keep reading when the output fails, so writers never block on a full pipe.
                let _ = output.write_all(telemetry::redact(&text).as_bytes());
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}
