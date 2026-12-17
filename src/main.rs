use std::io::{self, IsTerminal};
use std::process::ExitCode;

use hometop::app::Source;
use hometop::cli::{self, Parsed};

/// What a command line that doesn't parse exits with, as getopt-style tools do.
const USAGE_ERROR: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Ok(Parsed::Dashboard(source)) => dashboard(source),
        Ok(Parsed::Run(command)) => {
            let env = hometop::core::paths::current_env();
            match cli::run(command, &env, &mut io::stdout().lock()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("hometop: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(error) => {
            eprintln!("hometop: {error}\nRun `hometop --help` for usage.");
            ExitCode::from(USAGE_ERROR)
        }
    }
}

fn dashboard(source: Source) -> ExitCode {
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
    match hometop::app::run(source) {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            eprintln!("hometop: {error}");
            ExitCode::FAILURE
        }
    }
}
