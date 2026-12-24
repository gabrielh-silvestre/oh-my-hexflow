//! The same program under another file name, so the test build never overwrites `omhl`.

#[path = "../main.rs"]
mod entry;

fn main() -> std::process::ExitCode {
    entry::main()
}
