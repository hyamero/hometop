//! Taking the terminal over and giving it back (tui's `bindTerminal`), and the threads that read
//! input and signals.

use std::io::{self, Write};
use std::sync::mpsc::Sender;
use std::thread;

#[cfg(unix)]
use signal_hook::consts::{SIGCONT, SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};
#[cfg(unix)]
use signal_hook::iterator::Signals;

use crate::event::Event;

/// The alternate screen, bracketed paste, the kitty keyboard protocol's first level (so Escape and
/// ctrl+letter arrive as keys of their own), then every button, move and wheel turn in the SGR
/// form with alternate scroll off.
const ENTER: &[u8] =
    b"\x1b[?1049h\x1b[?2004h\x1b[>1u\x1b[H\x1b[2J\x1b[?1007l\x1b[?1003h\x1b[?1006h";

/// `ENTER` without the kitty level, whose push `LEAVE` pops only once, and without the clear, which
/// the renderer's full redraw does.
#[cfg(unix)]
const RETAKE: &[u8] = b"\x1b[?1049h\x1b[?2004h\x1b[?1007l\x1b[?1003h\x1b[?1006h";

/// Ends a synchronized update a crash or signal caught in the middle of, turns the mouse off, and
/// undoes `ENTER`.
const LEAVE: &[u8] = b"\x1b[?2026l\x1b[?1006l\x1b[?1003l\x1b[?1000l\x1b[0m\x1b[?25h\x1b[<u\x1b[?1007l\x1b[?2004l\x1b[?1049l";

pub fn enter(out: &mut impl Write) -> io::Result<()> {
    crossterm::terminal::enable_raw_mode()?;
    out.write_all(ENTER)?;
    out.flush()
}

/// Whether ctrl+z gives the terminal back to the shell: Windows consoles have no job control.
pub const SUSPENDS: bool = cfg!(unix);

/// Takes the terminal again after a stop this process didn't ask for, such as SIGSTOP: the shell
/// that ran meanwhile may have turned raw mode, the alternate screen or the mouse off.
#[cfg(unix)]
pub fn retake(out: &mut impl Write) -> io::Result<()> {
    crossterm::terminal::enable_raw_mode()?;
    out.write_all(RETAKE)?;
    out.flush()
}

/// Puts the terminal back; failures are ignored, as there is nothing left to show them on.
pub fn leave(out: &mut impl Write) {
    let _ = out.write_all(LEAVE);
    let _ = out.flush();
    let _ = crossterm::terminal::disable_raw_mode();
}

/// Puts the terminal back before the panic message is printed, on any thread. Release builds
/// abort after the hook; elsewhere the app exits too, rather than drawing on a terminal it gave up.
pub fn restore_on_panic() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        leave(&mut io::stdout());
        report(info);
        std::process::exit(101);
    }));
}

/// Who a stop reaches.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The whole process group, as the tty's ^Z: run through `npx` or the npm launcher, the shell
    /// waits on the launcher, so stopping only this process would leave the shell waiting too.
    Group,
    /// This process alone, for a SIGTSTP sent from outside: one sent to the pid stops nothing
    /// else, and one sent to the group already reached every member.
    Process,
}

/// What the main thread does about a signal the signals thread caught.
#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
pub enum SignalAction {
    /// Give the terminal back and exit with this status.
    Exit(u8),
    Stop(Stop),
    /// Take the terminal again and draw the whole screen.
    Resume,
}

#[cfg(unix)]
pub fn action_for(signal: i32) -> SignalAction {
    match signal {
        SIGTSTP => SignalAction::Stop(Stop::Process),
        SIGCONT => SignalAction::Resume,
        other => SignalAction::Exit(128 + other as u8),
    }
}

/// Gives the terminal back and stops with SIGTSTP's default action; returns once continued, with
/// the terminal taken again. A process the system won't stop (an orphaned process group) returns
/// at once.
#[cfg(unix)]
pub fn suspend(out: &mut impl Write, whom: Stop) -> io::Result<()> {
    leave(out);
    stop(whom);
    enter(out)
}

/// The signals thread's handler stays installed for SIGTSTP, so the default action (which a shell
/// reports as "suspended", and which the system skips for an orphaned group) is put in place just
/// for this signal. The stop takes effect as the signal is sent, so the handler goes back once the
/// process is continued.
#[cfg(unix)]
fn stop(whom: Stop) {
    let pid = match whom {
        Stop::Group => 0,
        // SAFETY: getpid has no preconditions.
        Stop::Process => unsafe { libc::getpid() },
    };
    // SAFETY: both `sigaction` structs are plain data, zeroed and then filled in by the calls that
    // take pointers to them; SIG_DFL with no flags is a valid action for SIGTSTP.
    unsafe {
        let mut default: libc::sigaction = std::mem::zeroed();
        default.sa_sigaction = libc::SIG_DFL;
        let mut handler: libc::sigaction = std::mem::zeroed();
        if libc::sigaction(SIGTSTP, &default, &mut handler) != 0 {
            return;
        }
        libc::kill(pid, SIGTSTP);
        libc::sigaction(SIGTSTP, &handler, std::ptr::null_mut());
    }
}

/// Sends every key, paste, mouse report and resize to the main thread, and `InputLost` if the
/// terminal can't be read. `read` blocks without a timeout, so the thread sleeps until the
/// terminal sends something.
pub fn spawn_input(tx: Sender<Event>) -> io::Result<()> {
    thread::Builder::new()
        .name("input".to_string())
        .spawn(move || forward_input(crossterm::event::read, &tx))?;
    Ok(())
}

fn forward_input(
    mut read: impl FnMut() -> io::Result<crossterm::event::Event>,
    tx: &Sender<Event>,
) {
    loop {
        let event = match read() {
            Ok(input) => Event::Input(input),
            Err(error) => {
                let _ = tx.send(Event::InputLost(error.to_string()));
                return;
            }
        };
        if tx.send(event).is_err() {
            return;
        }
    }
}

/// The signals whose default action would exit or stop without putting the terminal back, and
/// SIGCONT, after which whatever ran meanwhile may have changed the terminal.
#[cfg(unix)]
pub fn spawn_signals(tx: Sender<Event>) -> io::Result<()> {
    let mut signals = Signals::new([SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP, SIGCONT])?;
    thread::Builder::new()
        .name("signals".to_string())
        .spawn(move || {
            for signal in signals.forever() {
                if tx.send(Event::Signal(signal)).is_err() {
                    return;
                }
            }
        })?;
    Ok(())
}

/// In raw mode ctrl+c arrives as a key, and a closed console ends the process, so there is no
/// signal to wait for.
#[cfg(windows)]
pub fn spawn_signals(_tx: Sender<Event>) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_error_is_sent_on_and_ends_the_input_thread() {
        let mut reads = vec![
            Err(io::Error::other("Bad file descriptor")),
            Ok(crossterm::event::Event::FocusGained),
        ];
        let (tx, rx) = std::sync::mpsc::channel();
        forward_input(|| reads.pop().expect("no read after the error"), &tx);
        let sent: Vec<String> = rx.try_iter().map(|event| format!("{event:?}")).collect();
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert_eq!(sent[0], "Input(FocusGained)");
        assert!(
            sent[1].starts_with("InputLost(\"Bad file descriptor"),
            "{sent:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn signals_exit_with_128_plus_the_signal_stop_only_this_process_or_resume() {
        let mut cases = vec![
            (
                "an outside sigtstp",
                SIGTSTP,
                SignalAction::Stop(Stop::Process),
            ),
            ("sigcont", SIGCONT, SignalAction::Resume),
        ];
        for signal in [SIGHUP, SIGINT, SIGQUIT, SIGTERM] {
            cases.push((
                "an exit signal",
                signal,
                SignalAction::Exit(128 + signal as u8),
            ));
        }
        for (case, signal, expected) in cases {
            assert_eq!(action_for(signal), expected, "{case} {signal}");
        }
    }
}
