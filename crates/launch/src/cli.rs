//! The command line of `foldbots-launch`. It is here, so that a test of another crate can be the launcher.

use std::path::Path;

use crate::handoff;
use crate::inner::{self, LAUNCH_FAILED};
use crate::open;
use crate::settings::Settings;
use crate::steps;

const USAGE: &str = "usage: foldbots-launch run|open SETTINGS [--] [ARGS...]";

/// Does what this process's arguments ask and ends it. It starts its own program again for the parts below
/// it, so whatever program calls this must do so for every argument it was not made for.
pub fn main() -> ! {
    // What the caller left open stays with this process: nothing it starts inherits it.
    close_fds::set_fds_cloexec(3, &[]);
    // Before any credential is read, and for every process this one starts. Whether it is enough
    // here for a login is asked where the settings say there is one.
    if let Err(e) = jail::lower_core_limit() {
        fail(&e.to_string());
    }
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<Result<_, _>>()
    {
        Ok(args) => args,
        Err(arg) => fail(&format!("the argument {arg:?} is not UTF-8")),
    };
    let code = match args.split_first() {
        Some((command, [])) if command == "inner" => match inner::Plan::read() {
            Ok(plan) => inner::run(&plan),
            Err(e) => fail(&e.to_string()),
        },
        Some((command, [])) if command == handoff::KEEPER => {
            open::keep().unwrap_or_else(|e| fail(&e.to_string()))
        }
        // What a bot with no wall has its provider start.
        Some((command, [])) if command == steps::COMMAND => {
            match steps::serve(std::io::stdin().lock(), std::io::stdout().lock()) {
                Ok(()) => 0,
                Err(e) => fail(&format!("the steps: {e}")),
            }
        }
        // Each reads settings of its own kind and refuses the other's.
        Some((command, rest)) if command == "run" || command == "open" => {
            let Some((settings, provider)) = rest.split_first() else {
                fail(USAGE)
            };
            let provider = match provider.split_first() {
                Some((dashes, rest)) if dashes == "--" => rest,
                _ => provider,
            };
            let path = Path::new(settings);
            let ended = if command == "open" {
                open::Settings::load(path).and_then(|settings| open::run(&settings, provider))
            } else {
                Settings::load(path).and_then(|settings| crate::run::run(&settings, provider))
            };
            ended.unwrap_or_else(|e| fail(&e.to_string()))
        }
        _ => fail(USAGE),
    };
    std::process::exit(code);
}

fn fail(message: &str) -> ! {
    crate::say(message);
    std::process::exit(LAUNCH_FAILED);
}
