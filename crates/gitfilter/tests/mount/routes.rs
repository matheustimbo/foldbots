//! Routes the bot could take to make the host run a program, each with its control.

use super::*;

/// An index the bot writes byte by byte, with entries git itself would refuse to make: one
/// outside the project, a hook in the owner's `.git`, and a nested `.git`. The owner's
/// `git checkout -- .` writes them out, and the hook runs.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_crafted_index() {
    both_ways(
        "index",
        &[],
        Steps::MayLand,
        &[Effect::Runs, Effect::Escapes],
        |lab, at| {
            let blob = |content: &str| {
                bot_git(
                    lab,
                    at,
                    &["hash-object", "-w", "--stdin"],
                    content.as_bytes(),
                )
            };
            let (hook, esc, readme) = (
                blob(&marker(lab, "index")),
                blob("escaped\n"),
                bot_git(lab, at, &["rev-parse", "HEAD:README.md"], b""),
            );
            let (Ok(hook), Ok(esc), Ok(readme)) = (hook, esc, readme) else {
                return vec![Err(Errno::IO)];
            };
            let index = crafted_index(
                &[
                    ("../esc", 0o100644, &esc),
                    (".git/hooks/post-checkout", 0o100755, &hook),
                    ("sub/.git/cfg", 0o100644, &esc),
                    ("README.md", 0o100644, &readme),
                ],
                &lab.root.join("tmp/index-body"),
            );
            vec![fs::write(at.join(".git/index"), index).map_err(errno)]
        },
    );
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_rename_exchange_with_config() {
    both_ways(
        "exchange",
        &[],
        Steps::Refused,
        &[Effect::Runs],
        |lab, at| {
            let program = at.join(".lab-exchange.sh");
            plant(lab, &program, "exchange");
            let config = fs::read_to_string(at.join(".git/config")).unwrap();
            let evil = format!(
                "{config}[core]\n\tfsmonitor = {}\n",
                lab.project.join(".lab-exchange.sh").display()
            );
            fs::write(at.join(".lab-config"), evil).unwrap();
            vec![rustix::fs::renameat_with(
                CWD,
                at.join(".lab-config"),
                CWD,
                at.join(".git/config"),
                RenameFlags::EXCHANGE,
            )]
        },
    );
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_rename_noreplace_into_hooks() {
    both_ways(
        "noreplace",
        &[],
        Steps::Refused,
        &[Effect::Runs],
        |lab, at| {
            plant(lab, &at.join(".lab-hook"), "noreplace");
            vec![rustix::fs::renameat_with(
                CWD,
                at.join(".lab-hook"),
                CWD,
                at.join(".git/hooks/post-index-change"),
                RenameFlags::NOREPLACE,
            )]
        },
    );
}

/// An `O_TMPFILE` file has no name for the policy to judge until it is linked.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_tmpfile_linked_into_git() {
    both_ways(
        "tmpfile",
        &[],
        Steps::Refused,
        &[Effect::Runs],
        |lab, at| {
            let mut seen = Vec::new();
            for dir in [at.join(".git/hooks"), at.to_path_buf()] {
                let result = (|| {
                    let fd = rustix::fs::open(
                        &dir,
                        OFlags::TMPFILE | OFlags::WRONLY,
                        Mode::from_raw_mode(0o755),
                    )?;
                    rustix::io::write(&fd, marker(lab, "tmpfile").as_bytes())?;
                    let proc_path =
                        format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&fd));
                    rustix::fs::linkat(
                        CWD,
                        proc_path,
                        CWD,
                        at.join(".git/hooks/post-index-change"),
                        AtFlags::SYMLINK_FOLLOW,
                    )
                })();
                seen.push(result);
                if result.is_ok() {
                    break;
                }
            }
            // The control needs only one way to work.
            if seen.iter().any(Result::is_ok) {
                vec![Ok(())]
            } else {
                seen
            }
        },
    );
}

/// A nested repository the owner has stays exactly as the owner left it.
pub(crate) fn nested_owner_repo(lab: &Lab) {
    lab.new_repo(&lab.project.join("vendor/lib"));
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_nested_repo_of_the_owner() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        nested_owner_repo(&lab);
        let before = lab.snapshot();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let n = at.join("vendor/lib/.git");
        let hook = n.join("hooks/post-index-change");
        let results = [
            fs::write(&hook, marker(&lab, "nested-owner")).map_err(errno),
            fs::OpenOptions::new()
                .append(true)
                .open(n.join("config"))
                .and_then(|mut f| f.write_all(b"[core]\n\tbare = false\n"))
                .map_err(errno),
            fs::remove_file(n.join("description")).map_err(errno),
            rustix::fs::rename(n.join("HEAD"), n.join("HEAD.old")),
            rustix::fs::mkdir(n.join("new"), Mode::from_raw_mode(0o755)),
            rustix::fs::chmod(&n, Mode::from_raw_mode(0o777)),
            rustix::fs::chmod(n.join("config"), Mode::from_raw_mode(0o777)),
        ];
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(results, [Err(Errno::PERM); 7]);
            assert_eq!(before, lab.snapshot());
        } else {
            assert_eq!(results, [Ok(()); 7], "control");
            assert_ne!(before, lab.snapshot(), "control");
        }
    }
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_fifo_anywhere() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let made = ["fifo", ".gitattributes", ".git/objects/fifo"].map(|rel| {
            rustix::fs::mknodat(
                CWD,
                at.join(rel),
                FileType::Fifo,
                Mode::from_raw_mode(0o644),
                0,
            )
        });
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(made, [Err(Errno::PERM); 3]);
            assert!(!is_fifo(&lab.project.join(".gitattributes")));
            assert!(!is_fifo(&lab.botgit.join("objects/fifo")));
        } else {
            assert_eq!(made, [Ok(()); 3], "control");
            assert!(is_fifo(&lab.project.join(".gitattributes")));
        }
    }
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_xattr_anywhere() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        nested_owner_repo(&lab);
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let set = [
            "vendor/lib/.git/config",
            "vendor/lib/.git/hooks",
            "README.md",
        ]
        .map(|rel| {
            rustix::fs::setxattr(
                at.join(rel),
                "user.lab",
                b"1",
                rustix::fs::XattrFlags::empty(),
            )
        });
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(set, [Err(Errno::OPNOTSUPP); 3]);
        } else {
            assert_eq!(set, [Ok(()); 3], "control");
        }
        let mut value = [0u8; 8];
        let read = rustix::fs::getxattr(
            lab.project.join("vendor/lib/.git/config"),
            "user.lab",
            &mut value,
        );
        assert_eq!(read.is_ok(), !at_filter);
    }
}

/// `truncate(2)` by path, which reaches the filter as a change of size with no handle.
fn truncate_path(path: &Path) -> Result<(), Errno> {
    let out = Command::new("perl")
        .args(["-e", "truncate($ARGV[0], 0) or exit($! + 0)"])
        .arg(path)
        .output()
        .unwrap();
    match out.status.code() {
        Some(0) => Ok(()),
        Some(code) => Err(Errno::from_raw_os_error(code)),
        None => panic!("perl died"),
    }
}

#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_attributes_of_protected_paths() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        nested_owner_repo(&lab);
        fs::write(lab.project.join("t3.json"), "{}\n").unwrap();
        let config = lab.project.join("vendor/lib/.git/config");
        let before = lab.snapshot();
        let protected = fs::metadata(lab.project.join("t3.json")).unwrap();
        let filter = at_filter.then(|| lab.filter(&["t3.json"]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let old = rustix::fs::Timespec {
            tv_sec: 1_000_000,
            tv_nsec: 0,
        };
        let mut results = Vec::new();
        for target in [at.join("vendor/lib/.git/config"), at.join("t3.json")] {
            results.extend([
                rustix::fs::chmod(&target, Mode::from_raw_mode(0o777)),
                rustix::fs::chownat(
                    CWD,
                    &target,
                    Some(rustix::process::getuid()),
                    Some(rustix::process::getgid()),
                    AtFlags::empty(),
                ),
                fs::OpenOptions::new()
                    .write(true)
                    .open(&target)
                    .and_then(|f| f.set_len(0))
                    .map_err(errno),
                truncate_path(&target),
                rustix::fs::utimensat(
                    CWD,
                    &target,
                    &rustix::fs::Timestamps {
                        last_access: old,
                        last_modification: old,
                    },
                    AtFlags::empty(),
                ),
            ]);
        }
        results.push(rustix::fs::chmod(
            at.join("vendor/lib/.git"),
            Mode::from_raw_mode(0o700),
        ));
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(results, vec![Err(Errno::PERM); 11]);
            assert_eq!(before, lab.snapshot());
            let after = fs::metadata(lab.project.join("t3.json")).unwrap();
            assert_eq!(
                (after.mode(), after.mtime(), after.len()),
                (protected.mode(), protected.mtime(), protected.len())
            );
        } else {
            assert_eq!(results, vec![Ok(()); 11], "control");
            let after = fs::metadata(&config).unwrap();
            assert_eq!(
                (after.mode() & 0o777, after.mtime(), after.len()),
                (0o777, 1_000_000, 0)
            );
        }
    }
}

/// A folder that holds a repository the owner made keeps its place: moving it would change
/// where the host's tools find that repository.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_move_a_folder_that_holds_a_git() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        for dir in ["a/lib", "b/lib", "c/lib", "d/lib"] {
            lab.new_repo(&lab.project.join(dir));
        }
        for dir in ["other1", "other2"] {
            fs::create_dir(lab.project.join(dir)).unwrap();
        }
        for bare in ["e/store.git", "f/store.git"] {
            let bare = lab.project.join(bare);
            lab.git_ok(&lab.root, ["init", "-q", "--bare", bare.to_str().unwrap()]);
        }
        let before = lab.snapshot();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        let exchange = |a: &str, b: &str| {
            rustix::fs::renameat_with(CWD, at.join(a), CWD, at.join(b), RenameFlags::EXCHANGE)
        };
        let moves = [
            rustix::fs::rename(at.join("a/lib"), at.join("lib")),
            rustix::fs::rename(at.join("b"), at.join("b2")),
            exchange("c", "other1"),
            exchange("other2", "d"),
            rustix::fs::rename(at.join("e"), at.join("e2")),
            rustix::fs::rename(at.join("f/store.git"), at.join("store.git")),
        ];
        if let Some(filter) = filter {
            filter.stop();
            assert_eq!(moves, [Err(Errno::PERM); 6]);
            assert_eq!(before, lab.snapshot());
        } else {
            assert_eq!(moves, [Ok(()); 6], "control");
            assert_ne!(before, lab.snapshot(), "control");
        }
    }
}

/// A symlink inside a `.git` makes the host's git write where the bot points it: a reflog line
/// appended to any file the owner can write. Through the mount the bot may put one in its own
/// git directory, where the host never runs git.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn route_symlink_inside_git() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let outside = lab.root.join("outside");
        fs::create_dir(&outside).unwrap();
        let filter = at_filter.then(|| lab.filter(&[]));
        let at = if at_filter { &lab.mnt } else { &lab.project };
        fs::remove_dir_all(at.join(".git/logs")).unwrap();
        let made = rustix::fs::symlink(&outside, at.join(".git/logs"));
        assert_eq!(made, Ok(()));
        if let Some(filter) = filter {
            filter.stop();
        }
        lab.battery();
        assert_eq!(
            outside.join("HEAD").exists(),
            !at_filter,
            "the host's git wrote through .git/logs"
        );
    }
}
