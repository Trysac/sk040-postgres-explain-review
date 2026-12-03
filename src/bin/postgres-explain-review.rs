use std::env;
use std::io::{self, Write};
use std::process;

fn main() {
    let (code, stdout, stderr) = postgres_explain_review::run_cli(env::args());
    if !stdout.is_empty() {
        let _ = io::stdout().write_all(stdout.as_bytes());
    }
    if !stderr.is_empty() {
        let _ = io::stderr().write_all(stderr.as_bytes());
    }
    process::exit(code);
}
