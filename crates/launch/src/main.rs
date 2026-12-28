//! `foldbots-launch run SETTINGS [--] [PROVIDER ARGS...]` runs a bot's provider in the jail over
//! the `.git` filter's view and exits with its status. `foldbots-launch open` runs one with no wall.
//! See the `launch` crate's docs.

fn main() {
    launch::cli::main()
}
