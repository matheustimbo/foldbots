//! What a local user on the host reads of the launcher's chain while a bot runs: the command line
//! and the environment of every process, judged against the paths and values the launcher
//! handles, and whether the inner half runs in namespaces of its own. The user here is the launcher's own, who can read the environment of every process
//! of the chain that is not set-user-ID; another user reads command lines only.

use std::fs;
use std::time::Duration;

use crate::lab::{Lab, assert_nothing_left, finish, nonce, text, wait_for_file};
use crate::procs::{ROLES, Role, chain, seen};

const WAIT: &str = r#"touch "$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;

/// The needles each role may show on its command line, the rest must be absent. The launcher
/// shows what its caller wrote; `fusermount3` names the mount point, below the launcher's folder,
/// as libfuse starts it; the jail's command (the entry and its socket, the provider and its
/// arguments) stays on bubblewrap's command line by the jail's design.
fn cmdline_allows(role: Role) -> &'static [&'static str] {
    match role {
        Role::Launcher => &["settings"],
        Role::FuseHelper => &["private"],
        Role::JailBwrap | Role::Entry | Role::Provider => &["socket"],
        _ => &[],
    }
}

/// The needles each role may show in its environment: the launcher has its caller's, the entry
/// and the provider the jail's, the namespace's bubblewrap, the inner half and the filter the
/// settings' label, and every process the settings' search path, or nothing.
fn environ_allows(role: Role) -> &'static [&'static str] {
    match role {
        Role::Launcher => &["launcher-env", "home"],
        Role::Entry | Role::Provider => &["jail-env-value", "project", "state"],
        Role::NamespaceBwrap | Role::InnerHalf | Role::Filter | Role::FuseHelper => &["label"],
        _ => &[],
    }
}

/// Where each needle must show, so a reader that finds nothing proves nothing.
const CONTROLS: [(Role, &str, bool); 6] = [
    (Role::Filter, "label", false),
    (Role::Launcher, "settings", true),
    (Role::FuseHelper, "private", true),
    (Role::JailBwrap, "socket", true),
    (Role::Launcher, "launcher-env", false),
    (Role::Provider, "jail-env-value", false),
];

pub fn what_a_host_user_reads_of_the_chain() {
    let mut lab = Lab::new();
    let named = nonce();
    lab.add_env("LAB_NAMED", &named);
    let secret = nonce();
    let label = format!("{}/label-{}", lab.root.display(), nonce());
    lab.settings["label"] = serde_json::json!(label);
    let path = |p: &std::path::Path| p.display().to_string();
    let needles: Vec<(&str, String)> = vec![
        ("settings", path(&lab.settings_file)),
        ("project", path(&lab.project)),
        ("private", path(&lab.private)),
        ("state", path(&lab.state)),
        ("home", path(&lab.home)),
        ("owner-objects", path(&lab.project.join(".git/objects"))),
        ("socket", path(&lab.exit)),
        ("jail-env-value", named),
        ("launcher-env", secret.clone()),
        ("label", label),
        ("option:--setenv", "--setenv".into()),
        ("option:--bind", "--bind".into()),
        ("option:--unshare", "--unshare".into()),
        ("option:CAP_SYS_ADMIN", "CAP_SYS_ADMIN".into()),
        ("option:--bot-git", "--bot-git".into()),
        ("option:--protect", "--protect".into()),
        ("plan", "\"daemon\"".into()),
    ];
    let names: Vec<&str> = needles.iter().map(|(n, _)| *n).collect();
    let values: Vec<String> = needles.into_iter().map(|(_, v)| v).collect();

    let mut command = lab.launch(&["-c", WAIT]);
    command.env("LAB_LAUNCHER_SECRET", &secret);
    let mut child = command.spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let processes = chain(child.id());
    let report = seen(&processes, &values);
    let namespaces = |role: Role| -> Vec<Option<std::path::PathBuf>> {
        let pid = processes.iter().find(|p| p.role == role).map(|p| p.pid);
        ["user", "mnt", "pid"]
            .iter()
            .map(|kind| pid.and_then(|pid| fs::read_link(format!("/proc/{pid}/ns/{kind}")).ok()))
            .collect()
    };
    let (launcher_ns, inner_ns) = (namespaces(Role::Launcher), namespaces(Role::InnerHalf));
    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    let out = finish(child, Duration::from_secs(60));
    assert!(out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);

    let found = |flags: &[bool]| -> Vec<&str> {
        names
            .iter()
            .zip(flags)
            .filter(|(_, f)| **f)
            .map(|(n, _)| *n)
            .collect()
    };
    let mut wrong = Vec::new();
    println!("  the chain, from the host (needles found):");
    for s in &report {
        let cmdline = found(&s.cmdline);
        let environ = s.environ.as_deref().map(found);
        println!(
            "    {:<14} cmdline {cmdline:?} environ {}",
            format!("{:?}", s.role),
            environ
                .as_ref()
                .map_or("unreadable".into(), |e| format!("{e:?}"))
        );
        if s.role == Role::Unknown {
            wrong.push("a process of no known role".to_owned());
        }
        for name in cmdline {
            if !cmdline_allows(s.role).contains(&name) {
                wrong.push(format!("{:?} shows {name} on its command line", s.role));
            }
        }
        for name in environ.unwrap_or_default() {
            if !environ_allows(s.role).contains(&name) {
                wrong.push(format!("{:?} shows {name} in its environment", s.role));
            }
        }
    }
    for (kind, (launcher, inner)) in ["user", "mnt", "pid"]
        .iter()
        .zip(launcher_ns.iter().zip(&inner_ns))
    {
        let apart = launcher.is_some() && inner.is_some() && launcher != inner;
        println!("  the inner half's own {kind} namespace: {apart}");
        if !apart {
            wrong.push(format!(
                "the inner half is not in a {kind} namespace of its own"
            ));
        }
    }
    for role in ROLES {
        if !report.iter().any(|s| s.role == role) {
            wrong.push(format!("no {role:?} in the chain"));
        }
    }
    for (role, name, on_cmdline) in CONTROLS {
        let at = names.iter().position(|n| *n == name).expect("a needle");
        let shown = report.iter().filter(|s| s.role == role).any(|s| {
            if on_cmdline {
                s.cmdline[at]
            } else {
                s.environ.as_ref().is_some_and(|e| e[at])
            }
        });
        if !shown {
            wrong.push(format!("control: {role:?} does not show {name}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
