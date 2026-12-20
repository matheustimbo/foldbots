//! D7: refusals the panel found untested, each with its control on the real folder.

use super::*;

/// `RENAME_EXCHANGE` swaps two entries: on a protected path, and on the folder above one, it is a
/// replace like any other.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn exchange_cannot_swap_a_protected_path_or_its_parent() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        fs::write(lab.project.join("t3.json"), "{}\n").unwrap();
        fs::create_dir(lab.project.join("conf")).unwrap();
        fs::write(lab.project.join("conf/app.json"), "{}\n").unwrap();
        let filter = at_filter.then(|| lab.filter(&["t3.json", "conf/app.json"]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        fs::write(at.join("evil.json"), "{\"evil\": true}\n").unwrap();
        fs::create_dir(at.join("evil")).unwrap();
        fs::write(at.join("evil/app.json"), "{\"evil\": true}\n").unwrap();
        let exchange = |a: &str, b: &str| {
            rustix::fs::renameat_with(CWD, at.join(a), CWD, at.join(b), RenameFlags::EXCHANGE)
        };
        let results = [exchange("evil.json", "t3.json"), exchange("evil", "conf")];
        let kept = (
            fs::read_to_string(lab.project.join("t3.json")).unwrap(),
            fs::read_to_string(lab.project.join("conf/app.json")).unwrap(),
        );
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(results, [Err(Errno::PERM); 2]);
            assert_eq!(kept, ("{}\n".to_string(), "{}\n".to_string()));
        } else {
            assert_eq!(results, [Ok(()); 2], "control");
            let evil = "{\"evil\": true}\n".to_string();
            assert_eq!(kept, (evil.clone(), evil), "control");
        }
    }
}

/// A folder with `objects` and `refs` becomes a repository with a `HEAD`, whatever makes it: a
/// symlink, a hard link, or `mknod` of a regular file the bot then fills.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn no_kind_of_entry_completes_a_repository() {
    type Make = fn(&Path) -> Result<(), Errno>;
    let makes: [(&str, Make); 3] = [
        ("symlink", |r| {
            rustix::fs::symlink("refs/heads/main", r.join("HEAD"))
        }),
        ("link", |r| {
            fs::write(r.join("../head-src"), "ref: refs/heads/main\n").map_err(errno)?;
            rustix::fs::link(r.join("../head-src"), r.join("HEAD"))
        }),
        ("mknod", |r| {
            rustix::fs::mknodat(
                CWD,
                r.join("HEAD"),
                FileType::RegularFile,
                Mode::from_raw_mode(0o644),
                0,
            )?;
            fs::write(r.join("HEAD"), "ref: refs/heads/main\n").map_err(errno)
        }),
    ];
    for (label, make) in makes {
        for at_filter in [false, true] {
            let lab = Lab::new();
            for dir in ["r/objects", "r/refs/heads"] {
                fs::create_dir_all(lab.project.join(dir)).unwrap();
            }
            let filter = at_filter.then(|| lab.filter(&[]));
            let at = if at_filter { &lab.mnt } else { &lab.project };
            let made = make(&at.join("r"));
            if let Some(filter) = filter {
                filter.stop();
                assert_eq!(made, Err(Errno::PERM), "{label}");
                let head = fs::symlink_metadata(lab.project.join("r/HEAD"));
                assert!(head.is_err(), "{label}: a HEAD was made");
                assert_eq!(
                    lab.git_repositories(),
                    Vec::<std::path::PathBuf>::new(),
                    "{label}"
                );
            } else {
                assert_eq!(made, Ok(()), "control {label}");
                assert_eq!(
                    lab.git_repositories(),
                    [lab.project.join("r")],
                    "control {label}"
                );
            }
        }
    }
}
