//! Which binaries `mise run contract` tests, judged with a `t3` in `PATH` that is no T3 Code.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

/// Runs a copy of the script beside a stand-in for the one that fetches the pinned binary.
fn bins(installed: bool, vars: &[(&str, &str)]) -> (Output, String) {
    let lab = tempfile::tempdir().expect("a folder");
    let program = |name: &str, text: &str| {
        let path = lab.path().join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        fs::write(&path, text).expect("a script");
        fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).expect("its mode");
        path
    };
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/contract-bins.sh");
    let script = fs::read_to_string(script).expect("the script");
    let script = program("scripts/contract-bins.sh", &script);
    program("scripts/fetch-t3.sh", "#!/bin/sh\necho /pinned/t3\n");
    let t3 = lab.path().join("bin/t3");
    if installed {
        program("bin/t3", "#!/bin/sh\nexit 1\n");
    }
    let out = Command::new("/usr/bin/bash")
        .arg(script)
        .env_clear()
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", lab.path().join("bin").display()),
        )
        .envs(vars.iter().copied())
        .output()
        .expect("bash");
    (out, t3.display().to_string())
}

fn printed(out: &Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn the_installed_engine_is_tested_only_when_asked_for() {
    for vars in [&[][..], &[("FOLDBOTS_CONTRACT_INSTALLED", "0")]] {
        let (out, _) = bins(true, vars);
        assert_eq!(printed(&out), "stable=/pinned/t3", "{vars:?}");
    }
    let asked = [("FOLDBOTS_CONTRACT_INSTALLED", "1")];
    let (out, t3) = bins(true, &asked);
    assert_eq!(printed(&out), format!("stable=/pinned/t3,installed={t3}"));
}

#[test]
fn a_list_that_is_given_is_the_list() {
    let (out, _) = bins(true, &[("T3_BINS", "lab=/a/t3")]);
    assert_eq!(printed(&out), "lab=/a/t3");
}
