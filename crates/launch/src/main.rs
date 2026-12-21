//! `foldbots-launch run SETTINGS [--] [PROVIDER ARGS...]` runs a bot's provider in the jail over
//! the `.git` filter's view and exits with its status. `foldbots-launch plan SETTINGS` prints
//! the paths the filter would protect, and why, as JSON, and changes nothing. See the `launch`
//! crate's docs.

use std::path::Path;

use launch::inner::{self, LAUNCH_FAILED};
use launch::settings::Settings;

const USAGE: &str =
    "usage: foldbots-launch run SETTINGS [--] [ARGS...] | foldbots-launch plan SETTINGS";

fn main() {
    // What the caller left open stays with this process: nothing it starts inherits it.
    close_fds::set_fds_cloexec(3, &[]);
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<Result<_, _>>()
    {
        Ok(args) => args,
        Err(arg) => fail(&format!("the argument {arg:?} is not UTF-8")),
    };
    let code = match args.split_first() {
        Some((command, [plan])) if command == "inner" => match serde_json::from_str(plan) {
            Ok(plan) => inner::run(&plan),
            Err(e) => fail(&format!("the inner plan: {e}")),
        },
        Some((command, rest)) if command == "run" => {
            let Some((settings, provider)) = rest.split_first() else {
                fail(USAGE)
            };
            let provider = match provider.first().map(String::as_str) {
                Some("--") => &provider[1..],
                _ => provider,
            };
            let settings = load(settings);
            launch::run::run(&settings, provider).unwrap_or_else(|e| fail(&e.to_string()))
        }
        Some((command, [settings])) if command == "plan" => {
            let settings = load(settings);
            match launch::plan(&settings) {
                Ok(json) => {
                    println!("{json}");
                    0
                }
                Err(e) => fail(&e.to_string()),
            }
        }
        _ => fail(USAGE),
    };
    std::process::exit(code);
}

fn load(path: &str) -> Settings {
    Settings::load(Path::new(path)).unwrap_or_else(|e| fail(&e.to_string()))
}

fn fail(message: &str) -> ! {
    eprintln!("foldbots-launch: {message}");
    std::process::exit(LAUNCH_FAILED);
}
