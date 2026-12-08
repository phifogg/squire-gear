//! `squire`, the command line tool. So far only `--version`: enough to build, package and install it on every
//! Linux architecture (spike C, docs/rust-core.md). The real flags come in phase 4.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version"] => {
            println!("squire {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: squire --version");
            ExitCode::from(2)
        }
    }
}
