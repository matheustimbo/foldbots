//! `foldbots-node CONFIG`: the node service (the `service` crate) with T3 Code as its engine.
//! The configuration's `engine` section is [`t3_adapter::node`]'s.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(config), None) = (args.next(), args.next()) else {
        eprintln!("usage: foldbots-node CONFIG");
        return ExitCode::from(2);
    };
    service::run(Path::new(&config), t3_adapter::node::engine)
}
