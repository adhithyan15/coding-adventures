//! Binds the real stdin/stdout/stderr and filesystem to the CLI.  This file is
//! the only place in the MD04 stack that touches the host.

#![forbid(unsafe_code)]

use std::fs::File;
use std::io::{self, Read};
use std::process::ExitCode;

use mermaid_to_diagram_ir::{run, Host};

struct RealHost;

impl Host for RealHost {
    fn open(&self, path: &str) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(File::open(path)?))
    }

    fn stdin(&self) -> Box<dyn Read> {
        Box::new(io::stdin())
    }
}

fn main() -> ExitCode {
    // The bridge contains parser panics and reports them as JSON; silence the
    // default hook so a contained panic does not also spray stderr.
    std::panic::set_hook(Box::new(|_| {}));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args, &RealHost, &mut io::stdout(), &mut io::stderr());
    ExitCode::from(code as u8)
}
