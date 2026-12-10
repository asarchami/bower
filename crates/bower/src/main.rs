//! bower: the binary.

// This crate tests a path with `std::fs::metadata`, so it opts out of the
// workspace lint that keeps `bower-core` and `bower-ui` free of file calls.
#![allow(clippy::disallowed_methods)]

use std::process::ExitCode;

use bower::cli;

fn main() -> ExitCode {
    let args = match cli::parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{}", cli::USAGE);
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!("bower {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let Ok(cwd) = std::env::current_dir() else {
        eprintln!("cannot read the current directory");
        return ExitCode::from(1);
    };
    // The window boot arrives in W7. This build prints the first tab instead.
    let (at, _cursor) = cli::first_tab(args.path.as_deref(), &cwd, |path| {
        std::fs::metadata(path).is_ok_and(|meta| meta.is_dir())
    });
    println!("bower {}", env!("CARGO_PKG_VERSION"));
    println!("{at}");
    ExitCode::SUCCESS
}
