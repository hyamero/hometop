use std::io::{self, IsTerminal};
use std::process::ExitCode;

use hometop::app::Source;

fn main() -> ExitCode {
    if std::env::args().any(|arg| arg == "--version") {
        println!("{}", hometop::VERSION);
        return ExitCode::SUCCESS;
    }
    if !io::stdout().is_terminal() {
        eprintln!("hometop: needs a terminal to draw on; run it without redirecting its output");
        return ExitCode::FAILURE;
    }
    if !io::stdin().is_terminal() {
        eprintln!(
            "hometop: needs a terminal to read keys from; run it without redirecting its input"
        );
        return ExitCode::FAILURE;
    }
    let source = if std::env::args().any(|arg| arg == "--demo") {
        Source::Demo
    } else {
        Source::Live
    };
    match hometop::app::run(source) {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            eprintln!("hometop: {error}");
            ExitCode::FAILURE
        }
    }
}
