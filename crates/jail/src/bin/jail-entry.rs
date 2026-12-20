//! Runs inside the jail before the provider. See `jail::Entry`.

use jail::{ENTRY_FAILED, Entry};

fn main() {
    let code = match Entry::parse(std::env::args_os().skip(1)) {
        Ok(entry) => entry.run().unwrap_or_else(|error| {
            eprintln!("jail-entry: {error}");
            ENTRY_FAILED
        }),
        Err(usage) => {
            eprintln!("jail-entry: {usage}");
            ENTRY_FAILED
        }
    };
    std::process::exit(code);
}
