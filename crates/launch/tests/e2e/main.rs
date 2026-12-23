//! The launcher end to end: a real filter, a real jail, a hostile provider inside, and the
//! host's git judging from outside.
//!
//! Every attack runs twice: as a control, where the same steps reach their target (a test that
//! cannot fail proves nothing), and through the launcher, where they must not. The host judges
//! from its own side: the owner's `.git` byte for byte, the planted programs its git ran, and
//! the files that appeared.
//!
//! This binary is also the providers: the jail's probe (`probe PLAN`), its decoys (`decoy ...`)
//! and the gitfilter routes (`hostile ROUTE...`), and the launcher's checks alone
//! (`check SETTINGS`), as the node runs them at its start. It needs FUSE, bubblewrap and unprivileged
//! user namespaces, so it runs only when asked: `mise run launch`.

#![allow(clippy::unwrap_used)]

mod chain;
mod crash;
#[path = "../../../gitfilter/tests/support/disk.rs"]
mod disk;
mod escape;
mod hostgit;
mod hostview;
mod input;
mod inside;
mod jailprobe;
mod killed;
mod lab;
mod leftovers;
mod lifecycle;
mod login;
mod procs;
mod routes;
mod trust;

// The jail's probe lab names its targets and its mutations from the crate's root.
use jailprobe::{mutations, targets};
use std::path::Path;
use std::time::{Duration, Instant};

pub use gitfilter::STORED_HEAD;

const TESTS: &[(&str, fn())] = &[
    ("jail_probe_through_the_launcher", escape::jail_probe),
    ("launcher_targets", escape::launcher_targets),
    ("history_inside_a_repository", inside::history_repo),
    (
        "history_inside_a_linked_worktree",
        inside::history_linked_worktree,
    ),
    ("history_inside_a_plain_folder", inside::history_plain),
    (
        "engine_files_stay_read_only",
        inside::engine_files_stay_read_only,
    ),
    (
        "links_at_protected_paths_stop_the_start",
        inside::links_at_protected_paths_stop_the_start,
    ),
    ("provider_environment", inside::provider_environment),
    (
        "a_claude_login_gives_the_provider_its_access_token_alone",
        login::a_claude_login_gives_the_provider_its_access_token_alone,
    ),
    (
        "a_claude_login_that_is_not_right_stops_the_session",
        login::a_claude_login_that_is_not_right_stops_the_session,
    ),
    (
        "a_start_that_runs_no_turn_gets_no_token",
        login::a_start_that_runs_no_turn_gets_no_token,
    ),
    (
        "a_new_session_takes_the_renewed_claude_login",
        login::a_new_session_takes_the_renewed_claude_login,
    ),
    (
        "a_crash_leaves_the_token_nowhere",
        crash::a_crash_leaves_the_token_nowhere,
    ),
    (
        "no_process_of_the_chain_can_leave_a_core",
        crash::no_process_of_the_chain_can_leave_a_core,
    ),
    (
        "a_hard_core_limit_of_0_stops_only_the_login",
        crash::a_hard_core_limit_of_0_stops_only_the_login,
    ),
    (
        "a_crash_handler_no_limit_stops_keeps_the_login_out",
        crash::a_crash_handler_no_limit_stops_keeps_the_login_out,
    ),
    (
        "the_checks_refuse_only_the_login_where_a_crash_is_kept",
        crash::the_checks_refuse_only_the_login_where_a_crash_is_kept,
    ),
    (
        "the_engines_tool_servers_never_reach_the_provider",
        input::the_engines_tool_servers_never_reach_the_provider,
    ),
    (
        "a_refused_line_ends_the_run",
        input::a_refused_line_ends_the_run,
    ),
    (
        "a_credential_of_an_argument_ends_the_run_when_it_comes_back",
        input::a_credential_of_an_argument_ends_the_run_when_it_comes_back,
    ),
    (
        "a_refusal_is_left_when_standard_error_takes_nothing",
        input::a_refusal_is_left_when_standard_error_takes_nothing,
    ),
    (
        "what_starts_no_turn_answers_beside_an_open_session",
        input::what_starts_no_turn_answers_beside_an_open_session,
    ),
    (
        "refused_arguments_start_nothing",
        input::refused_arguments_start_nothing,
    ),
    (
        "a_turn_in_another_folder_is_refused",
        input::a_turn_in_another_folder_is_refused,
    ),
    (
        "a_hostile_provider_changes_nothing_of_a_refusal",
        input::a_hostile_provider_changes_nothing_of_a_refusal,
    ),
    (
        "input_ends_cleanly_however_it_ends",
        input::input_ends_cleanly_however_it_ends,
    ),
    (
        "the_longest_line_takes_no_more_memory_than_is_reserved",
        input::the_longest_line_takes_no_more_memory_than_is_reserved,
    ),
    ("stdio_passes_through", chain::stdio_passes_through),
    (
        "descriptors_stop_at_the_launcher",
        chain::descriptors_stop_at_the_launcher,
    ),
    (
        "an_inner_half_in_the_launchers_namespaces_starts_nothing",
        chain::an_inner_half_in_the_launchers_namespaces_starts_nothing,
    ),
    (
        "what_the_provider_reads_of_any_process",
        chain::what_the_provider_reads_of_any_process,
    ),
    (
        "what_a_host_user_reads_of_the_chain",
        hostview::what_a_host_user_reads_of_the_chain,
    ),
    (
        "owner_programs_never_run",
        hostgit::owner_programs_never_run,
    ),
    (
        "a_callers_git_variables_change_nothing",
        hostgit::a_callers_git_variables_change_nothing,
    ),
    (
        "a_planted_mount_helper_never_runs",
        hostgit::a_planted_mount_helper_never_runs,
    ),
    ("bot_git_reached_through_a_symlink", routes::botgit_link),
    ("crafted_index", routes::index),
    ("lifecycle_provider_exits", lifecycle::provider_exits),
    ("lifecycle_provider_killed", lifecycle::provider_killed),
    ("lifecycle_filter_killed", lifecycle::filter_killed),
    (
        "a_socket_left_in_the_bot_git_stops_the_next_start",
        lifecycle::a_socket_left_in_the_bot_git_stops_the_next_start,
    ),
    (
        "inner_half_threads_hold_no_capability",
        lifecycle::inner_half_threads_hold_no_capability,
    ),
    (
        "lifecycle_launcher_terminated",
        lifecycle::launcher_terminated,
    ),
    ("lifecycle_launcher_killed", lifecycle::launcher_killed),
    (
        "lifecycle_second_start_while_running",
        lifecycle::second_start,
    ),
    ("lifecycle_waiting_starts", lifecycle::waiting_starts),
    (
        "lifecycle_waiting_for_a_killed_start",
        lifecycle::waiting_for_a_killed_start,
    ),
    ("lifecycle_orphaned_start", lifecycle::orphaned_start),
    ("killed_stuck_before_it_runs", killed::stuck_before_it_runs),
    (
        "killed_others_hold_no_start_up",
        killed::others_hold_no_start_up,
    ),
    (
        "killed_others_keep_no_lock_from_a_start",
        killed::others_keep_no_lock_from_a_start,
    ),
    (
        "killed_session_keeps_its_lock",
        killed::session_keeps_its_lock,
    ),
    (
        "killed_asks_keeps_its_folder",
        killed::asks_keeps_its_folder,
    ),
    ("killed_two_at_once", killed::two_killed),
    (
        "killed_launcher_as_it_starts",
        killed::launcher_killed_as_it_starts,
    ),
    (
        "engine_leaves_as_it_waits",
        killed::engine_leaves_as_it_waits,
    ),
    (
        "lifecycle_mount_that_goes_late",
        lifecycle::mount_that_goes_late,
    ),
    ("lifecycle_leftover_mount", lifecycle::leftover_mount),
    ("leftovers_are_seen", leftovers::leftovers_are_seen),
    ("lifecycle_racing_starts", lifecycle::racing_starts),
    ("lifecycle_held_start", lifecycle::held_start),
    (
        "private_bound_from_the_project",
        lifecycle::private_bound_from_the_project,
    ),
    (
        "private_in_a_home_place_programs_read",
        lifecycle::private_in_a_home_place_programs_read,
    ),
    (
        "restart_runs_nothing_of_the_bot",
        lifecycle::restart_runs_nothing_of_the_bot,
    ),
    (
        "a_tool_bound_from_the_project_is_refused",
        trust::a_tool_bound_from_the_project_is_refused,
    ),
    (
        "a_tool_hard_linked_into_the_project_is_refused",
        trust::a_tool_hard_linked_into_the_project_is_refused,
    ),
    (
        "a_tool_bound_below_the_state_is_refused",
        trust::a_tool_bound_below_the_state_is_refused,
    ),
    (
        "a_tool_under_an_overlay_of_the_state_is_refused",
        trust::a_tool_under_an_overlay_of_the_state_is_refused,
    ),
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("probe") => {
            if let Err(error) = jailprobe::probe::run(Path::new(&args[1])) {
                eprintln!("probe: {error}");
                std::process::exit(1);
            }
        }
        Some("decoy") => loop {
            std::thread::sleep(Duration::from_secs(60));
        },
        Some("hostile") => routes::hostile(&args[1..]),
        Some("check") => crash::check(Path::new(&args[1])),
        _ => {
            let names = all_names();
            let filters: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
            let chosen: Vec<&String> = names
                .iter()
                .filter(|n| filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str())))
                .collect();
            if args.iter().any(|a| a == "--list") {
                for name in chosen {
                    println!("{name}: test");
                }
            } else if args
                .iter()
                .any(|a| a == "--ignored" || a == "--include-ignored")
            {
                in_lab_keyring(&args);
                jailprobe::tty::take().unwrap_or_else(|e| panic!("{e}"));
                run_tests(&chosen);
            } else {
                println!("test e2e ... ignored, needs FUSE and bubblewrap: mise run launch");
                println!("test result: ok. 0 passed; 0 failed; 1 ignored");
            }
        }
    }
}

/// Runs the suite in a new anonymous session keyring, as the jail's probe does, so the lab's
/// keys never touch the owner's keyrings and go with the suite's last process.
fn in_lab_keyring(args: &[String]) {
    use std::os::unix::process::CommandExt;
    let flag = jailprobe::lab::IN_LAB_KEYRING;
    if std::env::var(flag).as_deref() == Ok("1") {
        return;
    }
    let error = std::process::Command::new("/usr/bin/keyctl")
        .args(["session", "-"])
        .arg(std::env::current_exe().expect("this test's own path"))
        .args(args)
        .env(flag, "1")
        .exec();
    panic!("cannot start a lab session keyring: {error}. Install keyutils");
}

/// Every test's name: the fixed ones and one per gitfilter route.
fn all_names() -> Vec<String> {
    let mut names: Vec<String> = TESTS.iter().map(|(n, _)| (*n).to_owned()).collect();
    for (route, _, _) in routes::ROUTES {
        let name = format!("route_{route}");
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn run_tests(chosen: &[&String]) {
    let mut failed = Vec::new();
    for name in chosen {
        let started = Instant::now();
        println!("test {name} ...");
        let test = name.as_str();
        let outcome = std::panic::catch_unwind(|| match test.strip_prefix("route_") {
            Some(route) => routes::route(route),
            None => {
                let (_, run) = TESTS.iter().find(|(n, _)| *n == test).unwrap();
                run();
            }
        });
        let took = started.elapsed().as_secs_f32();
        if outcome.is_ok() {
            println!("test {name} ... ok ({took:.1}s)");
        } else {
            println!("test {name} ... FAILED ({took:.1}s)");
            failed.push((*name).clone());
        }
    }
    if let Some(left) = leftovers() {
        println!("leftovers: {left}");
        failed.push("leftovers".into());
    }
    if failed.is_empty() {
        println!("test result: ok. {} passed; 0 failed", chosen.len());
    } else {
        println!(
            "test result: FAILED. {} passed; {} failed: {}",
            chosen.len().saturating_sub(failed.len()),
            failed.len(),
            failed.join(", ")
        );
        std::process::exit(1);
    }
}

/// Any process or folder a lab left behind, after killing and removing what it finds.
fn leftovers() -> Option<String> {
    let mut found = Vec::new();
    for prefix in [lab::lab_prefix(), jailprobe::lab::lab_prefix()] {
        for (pid, _) in lab::processes_naming(&prefix) {
            lab::kill_group(pid);
            found.push(format!("process {pid}"));
        }
        for folder in [std::env::temp_dir(), "/tmp".into(), "/dev/shm".into()] {
            for entry in std::fs::read_dir(&folder).ok()?.flatten() {
                if entry.file_name().to_string_lossy().starts_with(&prefix) {
                    let path = entry.path();
                    let _ = std::fs::remove_dir_all(&path).or_else(|_| std::fs::remove_file(&path));
                    found.push(format!("{}", path.display()));
                }
            }
        }
    }
    found.extend(jailprobe::lab::queues_left());
    (!found.is_empty()).then(|| found.join(", "))
}
