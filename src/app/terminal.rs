//! Taking the terminal over and giving it back (tui's `bindTerminal`), and the threads that read
//! input and signals.

use std::io::{self, Write};
use std::sync::mpsc::Sender;
use std::thread;

use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};
use signal_hook::iterator::Signals;

use crate::event::Event;

/// The alternate screen, bracketed paste, the kitty keyboard protocol's first level (so Escape and
/// ctrl+letter arrive as keys of their own), then every button, move and wheel turn in the SGR
/// form with alternate scroll off.
const ENTER: &[u8] =
    b"\x1b[?1049h\x1b[?2004h\x1b[>1u\x1b[H\x1b[2J\x1b[?1007l\x1b[?1003h\x1b[?1006h";

/// Ends a synchronized update a crash or signal caught in the middle of, turns the mouse off, and
/// undoes `ENTER`.
const LEAVE: &[u8] = b"\x1b[?2026l\x1b[?1006l\x1b[?1003l\x1b[?1000l\x1b[0m\x1b[?25h\x1b[<u\x1b[?1007l\x1b[?2004l\x1b[?1049l";

pub fn enter(out: &mut impl Write) -> io::Result<()> {
    crossterm::terminal::enable_raw_mode()?;
    out.write_all(ENTER)?;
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

/// Gives the terminal back and stops the process as the shell's ctrl+z would; returns once it is
/// continued, with the terminal taken again. A process the system won't stop returns at once.
pub fn suspend(out: &mut impl Write) -> io::Result<()> {
    leave(out);
    let _ = signal_hook::low_level::raise(SIGTSTP);
    enter(out)
}

/// Sends every key, paste, mouse report and resize to the main thread. `read` blocks without a
/// timeout, so the thread sleeps until the terminal sends something.
pub fn spawn_input(tx: Sender<Event>) -> io::Result<()> {
    thread::Builder::new()
        .name("input".to_string())
        .spawn(move || {
            while let Ok(input) = crossterm::event::read() {
                if tx.send(Event::Input(input)).is_err() {
                    return;
                }
            }
        })?;
    Ok(())
}

/// The signals whose default action would exit without putting the terminal back.
pub fn spawn_signals(tx: Sender<Event>) -> io::Result<()> {
    let mut signals = Signals::new([SIGHUP, SIGINT, SIGQUIT, SIGTERM])?;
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
