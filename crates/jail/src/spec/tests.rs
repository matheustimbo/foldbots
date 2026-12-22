use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{Jail, Project, ProjectSource, ReadOnlyAt, Spec, View};
use crate::error::JailError;
use crate::test_support::Scratch;

fn spec(scratch: &Scratch) -> Spec {
    let project = scratch.dir("project");
    Spec {
        project: Project {
            inside: project.clone(),
            source: ProjectSource::Folder(project),
        },
        state: scratch.dir("state"),
        socket_dir: scratch.dir("exit"),
        read_only: vec![scratch.file("tools/helper").into()],
        env: vec![("PATH".into(), "/usr/bin".into())],
        program: "/usr/bin/provider".into(),
        args: vec![],
    }
}

fn check(scratch: &Scratch, change: impl FnOnce(&mut Spec)) -> Result<Jail, JailError> {
    let home = scratch.dir("home");
    let mut spec = spec(scratch);
    change(&mut spec);
    Jail::new(spec, &home)
}

fn project_at(spec: &mut Spec, path: PathBuf) {
    spec.project = Project {
        inside: path.clone(),
        source: ProjectSource::Folder(path),
    };
}

#[test]
fn a_plain_spec_makes_a_jail() {
    let scratch = Scratch::new();
    check(&scratch, |_| {}).expect("valid");
}

#[test]
fn a_relative_path_is_refused() {
    let scratch = Scratch::new();
    let error = check(&scratch, |s| s.state = "state".into()).expect_err("relative");
    assert!(
        matches!(error, JailError::NotCanonical { what: "state", .. }),
        "{error}"
    );
}

#[test]
fn a_path_through_a_symlink_is_refused() {
    let scratch = Scratch::new();
    let link = scratch.path("link");
    std::os::unix::fs::symlink(scratch.dir("real"), &link).expect("symlink");
    let error = check(&scratch, |s| s.state = link).expect_err("symlink");
    assert!(
        matches!(
            error,
            JailError::NotCanonical {
                canonical: Some(_),
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_path_with_dot_dot_is_refused() {
    let scratch = Scratch::new();
    let path = scratch.root().join("project/../state");
    let error = check(&scratch, |s| s.state = path).expect_err("dot dot");
    assert!(matches!(error, JailError::NotCanonical { .. }), "{error}");
}

#[test]
fn a_missing_path_is_refused() {
    let scratch = Scratch::new();
    let path = scratch.path("nowhere");
    let error = check(&scratch, |s| s.socket_dir = path).expect_err("missing");
    assert!(
        matches!(
            error,
            JailError::Missing {
                what: "socket folder",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn the_root_is_refused_as_project() {
    let scratch = Scratch::new();
    let error = check(&scratch, |s| project_at(s, "/".into())).expect_err("root");
    assert!(
        matches!(
            error,
            JailError::CoversHome {
                what: "project source",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn the_home_folder_and_folders_above_it_are_refused() {
    let scratch = Scratch::new();
    let home = scratch.path("home");
    let error = check(&scratch, |s| project_at(s, home)).expect_err("home");
    assert!(matches!(error, JailError::CoversHome { .. }), "{error}");
    let above = scratch.root().to_path_buf();
    let error = check(&scratch, |s| s.state = above).expect_err("above home");
    assert!(
        matches!(error, JailError::CoversHome { what: "state", .. }),
        "{error}"
    );
}

#[test]
fn a_folder_inside_home_is_allowed() {
    let scratch = Scratch::new();
    let inside = scratch.dir("home/work");
    check(&scratch, |s| project_at(s, inside)).expect("valid");
}

#[test]
fn a_project_shown_where_the_home_folder_is_is_refused() {
    let scratch = Scratch::new();
    let home = scratch.path("home");
    let error = check(&scratch, |s| s.project.inside = home).expect_err("home inside");
    assert!(
        matches!(
            error,
            JailError::CoversHome {
                what: "project",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn system_and_special_folders_are_refused() {
    let scratch = Scratch::new();
    // `/tmp` itself is also above this test's home folder, so it is left to the next test.
    for path in ["/usr", "/usr/share", "/proc/self", "/dev"] {
        let path = std::fs::canonicalize(path).expect("exists on Linux");
        let error =
            check(&scratch, |s| s.read_only = vec![path.clone().into()]).expect_err("system");
        assert!(
            matches!(error, JailError::System { .. }),
            "{}: {error}",
            path.display()
        );
    }
}

#[test]
fn tmp_itself_is_refused_and_a_folder_below_it_is_not() {
    let scratch = Scratch::new();
    let home = scratch.dir("home");
    let mut first = spec(&scratch);
    first.read_only = vec![PathBuf::from("/tmp").into()];
    let error = Jail::new(first, &home).expect_err("tmp");
    assert!(
        matches!(
            error,
            JailError::System { .. } | JailError::CoversHome { .. }
        ),
        "{error}"
    );
    let mut second = spec(&scratch);
    second.read_only = vec![PathBuf::from("/tmp").into()];
    let elsewhere = std::fs::canonicalize("/usr/share").expect("exists");
    let error = Jail::new(second, &elsewhere).expect_err("tmp with home elsewhere");
    assert!(matches!(error, JailError::System { .. }), "{error}");
    // The scratch folder lives below the temporary folder, `/tmp` on Linux by default.
    check(&scratch, |_| {}).expect("below tmp");
}

#[test]
fn a_bound_path_inside_another_is_refused() {
    let scratch = Scratch::new();
    type Set = fn(&mut Spec, PathBuf);
    let cases: [(&str, Set); 4] = [
        ("project/state", |s, p| s.state = p),
        ("project/exit", |s, p| s.socket_dir = p),
        ("state/exit", |s, p| s.socket_dir = p),
        ("exit/tool", |s, p| s.read_only = vec![p.into()]),
    ];
    for (path, set) in cases {
        let path = scratch.dir(path);
        let error = check(&scratch, |s| set(s, path.clone())).expect_err("nested");
        assert!(
            matches!(error, JailError::Nested { .. }),
            "{}: {error}",
            path.display()
        );
    }
    let above = scratch.root().join("project");
    let error = check(&scratch, |s| s.read_only = vec![above.into()]).expect_err("same as project");
    assert!(matches!(error, JailError::Nested { .. }), "{error}");
}

#[test]
fn a_relative_program_is_refused() {
    let scratch = Scratch::new();
    let error = check(&scratch, |s| s.program = "provider".into()).expect_err("relative");
    assert!(matches!(error, JailError::RelativeProgram(_)), "{error}");
}

#[test]
fn bad_environment_names_are_refused() {
    let scratch = Scratch::new();
    for name in ["", "A=B", "A\0B", "PATH"] {
        let error =
            check(&scratch, |s| s.env.push((name.into(), "x".into()))).expect_err("bad name");
        assert!(
            matches!(error, JailError::BadEnvName(_)),
            "{name:?}: {error}"
        );
    }
}

#[test]
fn a_nul_byte_is_refused() {
    let scratch = Scratch::new();
    let nul = || OsString::from("a\0b");
    let error = check(&scratch, |s| s.args.push(nul())).expect_err("nul arg");
    assert!(matches!(error, JailError::Nul(_)), "{error}");
    let error = check(&scratch, |s| s.env.push(("X".into(), nul()))).expect_err("nul value");
    assert!(matches!(error, JailError::Nul(_)), "{error}");
    let error = check(&scratch, |s| s.program = Path::new("/usr/bin/a\0b").into())
        .expect_err("nul program");
    assert!(matches!(error, JailError::Nul(_)), "{error}");
}

#[test]
fn dot_segments_and_repeated_or_trailing_slashes_are_refused() {
    let scratch = Scratch::new();
    let root = scratch.root().display().to_string();
    scratch.dir("state");
    for path in [
        format!("{root}/./state"),
        format!("{root}/state/."),
        format!("{root}//state"),
        format!("{root}/state/"),
    ] {
        let error = check(&scratch, |s| s.state = path.clone().into()).expect_err("not canonical");
        assert!(
            matches!(error, JailError::NotCanonical { what: "state", .. }),
            "{path}: {error}"
        );
    }
    let error = check(&scratch, |s| s.project.inside = "/.".into()).expect_err("/.");
    assert!(
        matches!(
            error,
            JailError::NotCanonical {
                what: "project",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn the_project_source_is_held_to_the_nesting_rule_on_the_host() {
    let scratch = Scratch::new();
    let source = scratch.dir("outer/src");
    type Set = fn(&mut Spec, PathBuf);
    let cases: [(&str, Set); 4] = [
        ("outer/src/exit", |s, p| s.socket_dir = p),
        ("outer/src/state", |s, p| s.state = p),
        ("outer/src/tools", |s, p| s.read_only = vec![p.into()]),
        ("outer", |s, p| s.state = p),
    ];
    for (path, set) in cases {
        let path = scratch.dir(path);
        let error = check(&scratch, |s| {
            s.project = Project {
                inside: "/srv/project".into(),
                source: ProjectSource::Folder(source.clone()),
            };
            set(s, path.clone());
        })
        .expect_err("nested on the host");
        assert!(
            matches!(error, JailError::Nested { .. }),
            "{}: {error}",
            path.display()
        );
    }
}

#[test]
fn named_folders_must_be_folders() {
    let scratch = Scratch::new();
    let file = scratch.file("a-file");
    type Set = fn(&mut Spec, PathBuf);
    let cases: [(&str, Set); 3] = [
        ("project source", |s, p| {
            s.project.source = ProjectSource::Folder(p)
        }),
        ("state", |s, p| s.state = p),
        ("socket folder", |s, p| s.socket_dir = p),
    ];
    for (what, set) in cases {
        let error = check(&scratch, |s| set(s, file.clone())).expect_err("a file");
        assert!(
            matches!(error, JailError::NotADirectory { what: w, .. } if w == what),
            "{what}: {error}"
        );
    }
}

#[test]
fn a_writable_folder_a_host_program_trusts_is_refused() {
    let scratch = Scratch::new();
    for path in ["/etc", "/run", "/var", "/srv", "/opt"] {
        let path = std::fs::canonicalize(path).expect("exists on the Linux hosts we test");
        let error = check(&scratch, |s| project_at(s, path.clone())).expect_err("trusted");
        assert!(
            matches!(error, JailError::Trusted { .. }),
            "{}: {error}",
            path.display()
        );
        let error = check(&scratch, |s| s.state = path.clone()).expect_err("trusted");
        assert!(
            matches!(error, JailError::Trusted { what: "state", .. }),
            "{}: {error}",
            path.display()
        );
    }
    let passwd = std::fs::canonicalize("/etc/passwd").expect("exists");
    check(&scratch, |s| s.read_only = vec![passwd.into()]).expect("read-only is fine");
}

fn shown_at(source: PathBuf, inside: &str) -> ReadOnlyAt {
    ReadOnlyAt {
        source,
        inside: inside.into(),
    }
}

#[test]
fn a_read_only_path_can_be_shown_at_a_path_of_its_own() {
    let scratch = Scratch::new();
    let tools = scratch.dir("tools");
    check(&scratch, |s| {
        s.read_only = vec![shown_at(tools.clone(), "/opt/tools")]
    })
    .expect("valid");
}

#[test]
fn a_read_only_paths_inside_path_follows_the_rules_inside() {
    let scratch = Scratch::new();
    let tools = scratch.dir("tools");
    let project = scratch.path("project").display().to_string();
    let cases = [
        (format!("{project}/tools"), "nested"),
        ("/usr/local/tools".to_owned(), "system"),
        ("/opt/./tools".to_owned(), "canonical"),
        (scratch.root().display().to_string(), "home"),
    ];
    for (inside, why) in cases {
        let error = check(&scratch, |s| {
            s.read_only = vec![shown_at(tools.clone(), &inside)]
        })
        .expect_err(why);
        let right = match why {
            "nested" => matches!(error, JailError::Nested { .. }),
            "system" => matches!(error, JailError::System { .. }),
            "canonical" => matches!(error, JailError::NotCanonical { .. }),
            _ => matches!(error, JailError::CoversHome { .. }),
        };
        assert!(right, "{inside}: {error}");
    }
}

#[test]
fn a_read_only_path_that_holds_a_socket_is_refused() {
    let scratch = Scratch::new();
    let tools = scratch.dir("tools");
    let socket = tools.join("service.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).expect("a socket");
    for path in [tools, socket] {
        let error =
            check(&scratch, |s| s.read_only = vec![path.clone().into()]).expect_err("a socket");
        assert!(
            matches!(error, JailError::HoldsSocket { .. }),
            "{}: {error}",
            path.display()
        );
    }
}

#[test]
fn debug_names_the_variables_and_hides_their_values() {
    let scratch = Scratch::new();
    let value = "a-lab-made-value-for-debug";
    let jail = check(&scratch, |s| s.env.push(("LAB_TOKEN".into(), value.into()))).expect("valid");
    for shown in [format!("{:?}", jail.spec), format!("{jail:?}")] {
        assert!(shown.contains("LAB_TOKEN"), "the name is missing");
        assert!(!shown.contains(value), "Debug shows an environment value");
    }
}

/// A folder below `/var/tmp`, removed on drop.
struct VarTmp(PathBuf);

impl VarTmp {
    fn new(name: &str) -> VarTmp {
        let path = PathBuf::from(format!("/var/tmp/jail-unit-{}-{name}", std::process::id()));
        std::fs::create_dir(&path).expect("a folder below /var/tmp");
        VarTmp(path)
    }
}

impl Drop for VarTmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn var_tmp_itself_is_refused_and_a_folder_below_it_is_not() {
    let scratch = Scratch::new();
    let var_tmp = std::fs::canonicalize("/var/tmp").expect("exists on Linux");
    type Set = fn(&mut Spec, PathBuf);
    let cases: [(&str, Set); 3] = [
        ("project source", |s, p| project_at(s, p)),
        ("state", |s, p| s.state = p),
        ("read-only path", |s, p| s.read_only = vec![p.into()]),
    ];
    for (what, set) in cases {
        let error = check(&scratch, |s| set(s, var_tmp.clone())).expect_err("/var/tmp");
        assert!(
            matches!(error, JailError::Shared { what: w, .. } if w == what),
            "{what}: {error}"
        );
    }
    let below = VarTmp::new("state");
    check(&scratch, |s| s.state = below.0.clone()).expect("below /var/tmp");
}

#[test]
fn a_writable_credential_or_startup_place_in_the_home_folder_is_refused() {
    let scratch = Scratch::new();
    for path in [
        "home/.config/bot",
        "home/.ssh",
        "home/.local/share/bot",
        "home/go",
    ] {
        let path = scratch.dir(path);
        let error = check(&scratch, |s| s.state = path.clone()).expect_err("a listed place");
        assert!(
            matches!(error, JailError::Trusted { what: "state", .. }),
            "{}: {error}",
            path.display()
        );
        let error = check(&scratch, |s| project_at(s, path.clone())).expect_err("listed place");
        assert!(matches!(error, JailError::Trusted { .. }), "{error}");
        check(&scratch, |s| s.read_only = vec![path.clone().into()]).expect("read-only is fine");
    }
}

#[test]
fn a_project_below_a_dot_folder_that_is_not_listed_makes_a_jail() {
    let scratch = Scratch::new();
    // Where the engine keeps its work trees.
    let worktree = scratch.dir("home/.t3/worktrees/repo/branch");
    check(&scratch, |s| project_at(s, worktree)).expect("a work tree below ~/.t3");
    let nested = scratch.dir("home/work/.cache");
    check(&scratch, |s| s.state = nested).expect("a dot folder deeper than the home's own");
}

#[test]
fn a_symlink_to_a_socket_in_a_read_only_folder_is_refused() {
    let scratch = Scratch::new();
    let tools = scratch.dir("tools");
    let service = scratch.dir("service");
    let socket = service.join("service.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).expect("a socket");
    std::os::unix::fs::symlink(&socket, tools.join("link.sock")).expect("a symlink");
    let error =
        check(&scratch, |s| s.read_only = vec![tools.clone().into()]).expect_err("linked socket");
    assert!(matches!(error, JailError::HoldsSocket { .. }), "{error}");
    std::fs::remove_file(tools.join("link.sock")).expect("remove the link");
    std::os::unix::fs::symlink(scratch.path("nowhere"), tools.join("dangling")).expect("a link");
    check(&scratch, |s| s.read_only = vec![tools.clone().into()]).expect("a dangling link is fine");
}

#[test]
fn a_socket_at_the_top_of_the_project_or_the_state_is_refused() {
    let scratch = Scratch::new();
    for (folder, what) in [("project", "project source"), ("state", "state")] {
        let socket = scratch.dir(folder).join("host.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).expect("a socket");
        let error = check(&scratch, |_| {}).expect_err("a socket");
        assert!(
            matches!(error, JailError::HoldsSocket { what: w, .. } if w == what),
            "{folder}: {error}"
        );
        drop(listener);
        std::fs::remove_file(&socket).expect("remove the socket");
    }
    check(&scratch, |_| {}).expect("no socket left");
}

#[test]
fn a_link_that_does_not_resolve_at_the_top_of_the_project_or_the_state_is_no_socket() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new();
    let locked = scratch.dir("locked");
    for folder in ["project", "state"] {
        let top = scratch.dir(folder);
        // A loop, and a link into a folder this process cannot search.
        std::os::unix::fs::symlink(top.join("loop"), top.join("loop")).expect("a loop");
        std::os::unix::fs::symlink(locked.join("inside"), top.join("locked")).expect("a link");
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("lock");
    let made = check(&scratch, |_| {});
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("unlock");
    made.expect("links that lead nowhere hold no socket");
}

/// A view of `owner` shown at `/srv/project`, with the bot's git directory and the mount point in
/// `private`.
fn view_of(scratch: &Scratch, owner: &str) -> ProjectSource {
    ProjectSource::View(View {
        mount: scratch.dir("private/mnt"),
        project: scratch.dir(owner),
        git: scratch.dir("private/git"),
    })
}

fn at_srv(spec: &mut Spec, source: ProjectSource) {
    spec.project = Project {
        inside: "/srv/project".into(),
        source,
    };
}

#[test]
fn a_view_may_show_its_projects_own_git_objects_read_only() {
    let scratch = Scratch::new();
    let objects = scratch.dir("owner/.git/objects");
    check(&scratch, |s| {
        at_srv(s, view_of(&scratch, "owner"));
        s.read_only = vec![shown_at(objects.clone(), "/run/owner-objects")];
    })
    .expect("the view never shows the project's own .git");
}

#[test]
fn only_a_view_and_only_its_projects_git_lift_the_nesting_rule() {
    let scratch = Scratch::new();
    let owner = scratch.dir("owner");
    let objects = scratch.dir("owner/.git/objects");
    let work = scratch.dir("owner/src");
    let error = check(&scratch, |s| {
        at_srv(s, ProjectSource::Folder(owner.clone()));
        s.read_only = vec![shown_at(objects.clone(), "/run/owner-objects")];
    })
    .expect_err("a plain folder shows its .git writable");
    assert!(matches!(error, JailError::Nested { .. }), "{error}");
    for (source, why) in [
        (&work, "the view shows src writable"),
        (&owner, "the project"),
    ] {
        let error = check(&scratch, |s| {
            at_srv(s, view_of(&scratch, "owner"));
            s.read_only = vec![shown_at(source.clone(), "/run/owner-objects")];
        })
        .expect_err(why);
        assert!(matches!(error, JailError::Nested { .. }), "{why}: {error}");
    }
    let error = check(&scratch, |s| {
        at_srv(s, view_of(&scratch, "owner"));
        s.socket_dir = scratch.dir("owner/.git/exit");
    })
    .expect_err("only a read-only path");
    assert!(matches!(error, JailError::Nested { .. }), "{error}");
}

#[test]
fn a_views_folders_are_held_to_the_rules_of_a_writable_host_folder() {
    let scratch = Scratch::new();
    let error = check(&scratch, |s| {
        at_srv(
            s,
            ProjectSource::View(View {
                mount: scratch.dir("owner/mnt"),
                project: scratch.dir("owner"),
                git: scratch.dir("private/git"),
            }),
        );
    })
    .expect_err("mount point inside the project");
    assert!(matches!(error, JailError::Nested { .. }), "{error}");
    let error = check(&scratch, |s| {
        at_srv(
            s,
            ProjectSource::View(View {
                mount: scratch.dir("private/mnt"),
                project: scratch.dir("owner"),
                git: scratch.dir("owner/.git"),
            }),
        );
    })
    .expect_err("bot's git directory inside the project");
    assert!(matches!(error, JailError::Nested { .. }), "{error}");
    let etc = std::fs::canonicalize("/etc").expect("exists");
    let error = check(&scratch, |s| {
        at_srv(
            s,
            ProjectSource::View(View {
                mount: scratch.dir("private/mnt"),
                project: etc.clone(),
                git: scratch.dir("private/git"),
            }),
        );
    })
    .expect_err("a trusted folder written through the mount");
    assert!(
        matches!(
            error,
            JailError::Trusted {
                what: "project source",
                ..
            }
        ),
        "{error}"
    );
    let file = scratch.file("a-file");
    let error = check(&scratch, |s| {
        at_srv(
            s,
            ProjectSource::View(View {
                mount: scratch.dir("private/mnt"),
                project: scratch.dir("owner"),
                git: file.clone(),
            }),
        );
    })
    .expect_err("not a folder");
    assert!(
        matches!(
            error,
            JailError::NotADirectory {
                what: "bot's git directory",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_socket_at_the_top_of_a_views_folders_is_refused() {
    let scratch = Scratch::new();
    for (folder, what) in [
        ("owner", "project source"),
        ("private/git", "bot's git directory"),
    ] {
        let socket = scratch.dir(folder).join("host.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).expect("a socket");
        let error =
            check(&scratch, |s| at_srv(s, view_of(&scratch, "owner"))).expect_err("a socket");
        assert!(
            matches!(error, JailError::HoldsSocket { what: w, .. } if w == what),
            "{folder}: {error}"
        );
        drop(listener);
        std::fs::remove_file(&socket).expect("remove the socket");
    }
    check(&scratch, |s| at_srv(s, view_of(&scratch, "owner"))).expect("no socket left");
}

/// Before the launch a view's mount point and git directory may be missing, and nothing makes
/// them; every other rule holds, and one that is there is judged as it is.
#[test]
fn before_a_view_exists_only_its_own_folders_may_be_missing() {
    let scratch = Scratch::new();
    let home = scratch.dir("home");
    let private = scratch.dir("private");
    let (mount, git) = (private.join("mnt"), private.join("git"));
    let view = |mount: &Path, git: &Path| {
        let mut spec = spec(&scratch);
        spec.project.source = ProjectSource::View(View {
            mount: mount.to_path_buf(),
            project: scratch.dir("project"),
            git: git.to_path_buf(),
        });
        spec
    };
    Jail::new(view(&mount, &git), &home).expect_err("a launch needs both");
    Jail::before_view(view(&mount, &git), &home).expect("both missing");
    assert!(!mount.exists() && !git.exists(), "made on disk");

    let refused = |spec| Jail::before_view(spec, &home).expect_err("refused");
    let mut gone = view(&mount, &git);
    gone.state = private.join("gone");
    assert!(matches!(
        refused(gone),
        JailError::Missing { what: "state", .. }
    ));
    let below_state = scratch.dir("state").join("git");
    assert!(matches!(
        refused(view(&mount, &below_state)),
        JailError::Nested { .. }
    ));
    assert!(matches!(
        refused(view(&mount, &private.join("gone/git"))),
        JailError::Missing { .. }
    ));
    // A name longer than any folder takes: looking at it fails, and it is not missing.
    let unseen = private.join("x".repeat(300));
    for (mount, git) in [(&unseen, &git), (&mount, &unseen)] {
        assert!(matches!(
            refused(view(mount, git)),
            JailError::Missing { source, .. } if source.kind() != std::io::ErrorKind::NotFound
        ));
    }
    std::os::unix::fs::symlink("/nonexistent", &mount).expect("symlink");
    assert!(matches!(
        refused(view(&mount, &git)),
        JailError::Missing { .. }
    ));
}
