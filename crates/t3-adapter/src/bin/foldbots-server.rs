//! `foldbots-server --config <absolute path>`: the central service (the `central` crate) with T3
//! Code as its engine. The configuration's `engine` section is [`t3_adapter::central`]'s.

use std::process::ExitCode;

fn main() -> ExitCode {
    central::run(std::env::args_os(), t3_adapter::central::engine)
}
