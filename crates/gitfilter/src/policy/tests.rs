//! The policy's rules, case by case.

use super::*;

fn p(path: &str) -> ProjectPath {
    if path.is_empty() {
        return ProjectPath::root();
    }
    ProjectPath::parse(OsStr::new(path)).unwrap_or_else(|| panic!("bad test path {path}"))
}

fn policy() -> Policy {
    Policy::new(vec![p("t3.json"), p("conf/app.json"), p(".husky/_")])
}

fn at(path: &ProjectPath) -> Place<'_> {
    Place {
        side: Side::Project,
        path,
    }
}

fn git(path: &ProjectPath) -> Place<'_> {
    Place {
        side: Side::BotGit,
        path,
    }
}

const FREE: Found = Found {
    in_repository: false,
    siblings: RepoNames {
        head: false,
        commondir: false,
        objects: false,
        refs: false,
    },
};

fn create(path: &str, kind: Kind) -> Result<(), Refusal> {
    policy().check(Op::Create {
        at: at(&p(path)),
        found: FREE,
        kind,
    })
}

fn change(path: &str) -> Result<(), Refusal> {
    policy().check(Op::Change {
        at: at(&p(path)),
        found: FREE,
        mode: true,
    })
}

fn remove(path: &str) -> Result<(), Refusal> {
    policy().check(Op::Remove {
        at: at(&p(path)),
        found: FREE,
    })
}

fn rename(from: &str, to: &str) -> Result<(), Refusal> {
    policy().check(Op::Rename {
        from: at(&p(from)),
        from_found: FREE,
        to: at(&p(to)),
        to_found: FREE,
        exchange: false,
        holds_repository: false,
    })
}

fn link(from: &str, to: &str) -> Result<(), Refusal> {
    policy().check(Op::Link {
        from: at(&p(from)),
        from_found: FREE,
        to: at(&p(to)),
        to_found: FREE,
    })
}

use Kind::*;
use Refusal::*;

#[test]
fn names_are_single_plain_components() {
    for bad in ["", ".", "..", "a/b", "/", "a\0b"] {
        assert_eq!(Name::new(OsStr::new(bad)), None, "{bad:?}");
    }
    for good in ["a", "...", ".git", "a b", "é"] {
        assert!(Name::new(OsStr::new(good)).is_some(), "{good:?}");
    }
}

#[test]
fn project_paths_are_relative_and_plain() {
    for bad in ["", "/t3.json", "a//b", "a/./b", "a/../b", "..", "a/"] {
        assert_eq!(ProjectPath::parse(OsStr::new(bad)), None, "{bad:?}");
    }
    assert_eq!(p("conf/app.json").components().len(), 2);
    assert_eq!(
        p("conf/app.json").to_os_string(),
        OsString::from("conf/app.json")
    );
    assert_eq!(ProjectPath::root().to_os_string(), OsString::from("."));
}

#[test]
fn work_tree_changes_are_free() {
    assert_eq!(create("src/main.rs", File), Ok(()));
    assert_eq!(create("src", Directory), Ok(()));
    assert_eq!(create("link", Symlink), Ok(()));
    assert_eq!(create("dev.sock", Socket), Ok(()));
    assert_eq!(change("README.md"), Ok(()));
    assert_eq!(remove("README.md"), Ok(()));
    assert_eq!(rename("a", "b/c"), Ok(()));
    assert_eq!(link("a", "b"), Ok(()));
    for name in [
        ".gitignore",
        ".gitmodules",
        "a.git",
        "HEAD",
        "objects",
        "refs",
    ] {
        assert_eq!(create(name, File), Ok(()), "{name}");
    }
}

#[test]
fn the_bot_git_directory_is_the_bot_s() {
    let check = |op: Op<'_>| policy().check(op);
    for path in [
        "config",
        "hooks/post-commit",
        "HEAD",
        "index",
        "x/.git/y",
        "commondir",
    ] {
        let path = p(path);
        for kind in [File, Directory, Symlink, Socket] {
            let op = Op::Create {
                at: git(&path),
                found: FREE,
                kind,
            };
            assert_eq!(check(op), Ok(()), "{path:?} {kind:?}");
        }
        let op = Op::Change {
            at: git(&path),
            found: FREE,
            mode: true,
        };
        assert_eq!(check(op), Ok(()));
        assert_eq!(
            check(Op::Remove {
                at: git(&path),
                found: FREE
            }),
            Ok(())
        );
    }
    let (fifo, root) = (p("objects/fifo"), ProjectPath::root());
    for kind in [Fifo, Device] {
        let op = Op::Create {
            at: git(&fifo),
            found: FREE,
            kind,
        };
        assert_eq!(check(op), Err(SpecialFile));
    }
    assert_eq!(
        check(Op::Remove {
            at: git(&root),
            found: FREE
        }),
        Err(Root)
    );
    let chmod = Op::Change {
        at: git(&root),
        found: FREE,
        mode: true,
    };
    assert_eq!(check(chmod), Err(Root));
    let touch = Op::Change {
        at: git(&root),
        found: FREE,
        mode: false,
    };
    assert_eq!(check(touch), Ok(()));
}

#[test]
fn no_move_or_link_between_the_two_sides() {
    let (a, b) = (p("a"), p("hooks/a"));
    for (from, to) in [(at(&a), git(&b)), (git(&b), at(&a))] {
        let rename = Op::Rename {
            from,
            from_found: FREE,
            to,
            to_found: FREE,
            exchange: false,
            holds_repository: false,
        };
        assert_eq!(policy().check(rename), Err(CrossesSides));
        let link = Op::Link {
            from,
            from_found: FREE,
            to,
            to_found: FREE,
        };
        assert_eq!(policy().check(link), Err(CrossesSides));
    }
}

#[test]
fn nothing_named_git_and_nothing_inside_one_in_the_project() {
    for path in [
        ".GIT",
        ".Git",
        "nested/.git",
        "a/b/c/.git",
        "x/.gIt",
        "nested/.git/config",
        "nested/.git/objects/ab/cd",
        "nested/.git/index",
        "a/.GIT/HEAD",
    ] {
        for kind in [File, Directory, Symlink] {
            assert_eq!(create(path, kind), Err(GitEntry), "create {path} {kind:?}");
        }
        assert_eq!(change(path), Err(GitEntry), "change {path}");
        assert_eq!(remove(path), Err(GitEntry), "remove {path}");
        assert_eq!(rename(path, "moved"), Err(GitEntry), "rename from {path}");
        assert_eq!(rename("dir", path), Err(GitEntry), "rename to {path}");
        assert_eq!(link("file", path), Err(GitEntry), "link to {path}");
        assert_eq!(link(path, "file"), Err(GitEntry), "link from {path}");
    }
}

#[test]
fn nothing_inside_a_repository_of_plain_folders_changes() {
    let inside = Found {
        in_repository: true,
        ..FREE
    };
    let path = p("store/config");
    let policy = policy();
    assert_eq!(
        policy.check(Op::Create {
            at: at(&path),
            found: inside,
            kind: Directory
        }),
        Err(InsideRepository)
    );
    assert_eq!(
        policy.check(Op::Change {
            at: at(&path),
            found: inside,
            mode: false
        }),
        Err(InsideRepository)
    );
    assert_eq!(
        policy.check(Op::Remove {
            at: at(&path),
            found: inside
        }),
        Err(InsideRepository)
    );
    assert!(!policy.writable(at(&path), inside));
}

#[test]
fn the_name_that_completes_a_repository_is_refused() {
    let with = |names: &[&str]| {
        let mut found = FREE;
        for name in names {
            found.siblings = found.siblings.with(&Name::new(OsStr::new(name)).unwrap());
        }
        found
    };
    let cases: [(&[&str], &str, bool); 10] = [
        (&["objects", "refs"], "HEAD", false),
        (&["objects", "refs"], "head", false),
        (&["HEAD", "objects"], "refs", false),
        (&["HEAD", "refs"], "OBJECTS", false),
        (&["HEAD"], "commondir", false),
        (&["commondir"], "HEAD", false),
        (&["HEAD"], "objects", true),
        (&["objects", "refs"], "config", true),
        (&["HEAD", "objects", "refs"], "config", true),
        (&[], "HEAD", true),
    ];
    for (present, name, allowed) in cases {
        let path = p(&format!("d/{name}"));
        let found = with(present);
        let expect = if allowed {
            Ok(())
        } else {
            Err(CompletesRepository)
        };
        for kind in [File, Directory, Symlink] {
            let op = Op::Create {
                at: at(&path),
                found,
                kind,
            };
            assert_eq!(policy().check(op), expect, "{present:?} + {name}");
        }
        let source = p("x");
        let moved = Op::Rename {
            from: at(&source),
            from_found: FREE,
            to: at(&path),
            to_found: found,
            exchange: false,
            holds_repository: false,
        };
        assert_eq!(policy().check(moved), expect, "rename onto {name}");
        let linked = Op::Link {
            from: at(&source),
            from_found: FREE,
            to: at(&path),
            to_found: found,
        };
        assert_eq!(policy().check(linked), expect, "link onto {name}");
        let exchanged = Op::Rename {
            from: at(&source),
            from_found: FREE,
            to: at(&path),
            to_found: found,
            exchange: true,
            holds_repository: false,
        };
        assert_eq!(
            policy().check(exchanged),
            Ok(()),
            "an exchange changes no names"
        );
    }
    assert!(with(&["HEAD", "commondir"]).siblings.is_repository());
    assert!(with(&["HEAD", "objects", "refs"]).siblings.is_repository());
    assert!(
        !with(&["objects", "refs", "commondir"])
            .siblings
            .is_repository()
    );
}

#[test]
fn a_folder_that_holds_a_repository_stays_where_it_is() {
    for exchange in [false, true] {
        let (from, to) = (p("vendor/lib"), p("lib"));
        let moved = policy().check(Op::Rename {
            from: at(&from),
            from_found: FREE,
            to: at(&to),
            to_found: FREE,
            exchange,
            holds_repository: true,
        });
        assert_eq!(moved, Err(MovesRepository));
    }
}

#[test]
fn no_fifo_or_device_anywhere() {
    for path in ["fifo", "src/fifo", ".gitmodules"] {
        assert_eq!(create(path, Fifo), Err(SpecialFile), "{path}");
        assert_eq!(create(path, Device), Err(SpecialFile), "{path}");
    }
}

#[test]
fn a_protected_path_protects_its_subtree() {
    for path in [
        "t3.json",
        "T3.JSON",
        "conf/app.json",
        "conf/app.json/x",
        ".husky/_",
        ".husky/_/pre-commit",
        ".HUSKY/_/a/b",
    ] {
        for kind in [File, Directory, Symlink] {
            assert_eq!(create(path, kind), Err(Protected), "create {path} {kind:?}");
        }
        assert_eq!(change(path), Err(Protected), "{path}");
        assert_eq!(remove(path), Err(Protected), "{path}");
        assert_eq!(rename(path, "x"), Err(Protected), "{path}");
        assert_eq!(rename("x", path), Err(Protected), "{path}");
        assert_eq!(link(path, "x"), Err(Protected), "{path}");
        assert_eq!(link("x", path), Err(Protected), "{path}");
        assert!(!policy().writable(at(&p(path)), FREE), "{path}");
    }
    for path in [
        "t3.json.bak",
        "conf/other.json",
        ".husky/pre-commit",
        ".husky/_x",
    ] {
        assert_eq!(create(path, File), Ok(()), "{path}");
    }
}

#[test]
fn folders_above_a_protected_path_stay_folders_and_stay_put() {
    for path in ["conf", ".husky", ".HUSKY"] {
        assert_eq!(create(path, Directory), Ok(()), "{path}");
        assert_eq!(change(path), Ok(()), "{path}");
        for kind in [File, Symlink, Socket] {
            assert_eq!(create(path, kind), Err(AboveProtected), "{path} {kind:?}");
        }
        assert_eq!(remove(path), Err(AboveProtected), "{path}");
        assert_eq!(rename(path, "x"), Err(AboveProtected), "{path}");
        assert_eq!(rename("x", path), Err(AboveProtected), "{path}");
        assert_eq!(link("x", path), Err(AboveProtected), "{path}");
    }
}

#[test]
fn the_roots_never_move_and_keep_their_mode() {
    assert_eq!(rename("", "x"), Err(Root));
    assert_eq!(rename("x", ""), Err(Root));
    assert_eq!(remove(""), Err(Root));
    assert_eq!(change(""), Err(Root));
    let root = ProjectPath::root();
    let touch = Op::Change {
        at: at(&root),
        found: FREE,
        mode: false,
    };
    assert_eq!(policy().check(touch), Ok(()));
}
