//! A command line over `cera-core`, for checking the core end to end with no window (ARCHITECTURE.md, "What Cera
//! adds in Rust").

use std::process::ExitCode;

const USAGE: &str = "usage: cera-dev sign-in-url <device code>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["sign-in-url", code] => match cera_core::sign_in::DeviceCode::parse(code) {
            Ok(code) => {
                println!("{}", code.sign_in_url());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("cera-dev: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
