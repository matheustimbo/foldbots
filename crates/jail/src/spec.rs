//! What a jail holds, and the checks that turn a [`Spec`] into a [`Jail`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::JailError;
use crate::paths::{
    Bound, apart, canonical, folder, has_nul, lexically_normal, no_socket, outside_home_and_system,
    untrusted,
};

/// Everything a jail holds. [`Jail::new`] checks it.
#[derive(Debug, Clone)]
pub struct Spec {
    /// The project folder, read-write.
    pub project: Project,
    /// The bot's state folder, read-write, at its own path.
    pub state: PathBuf,
    /// The folder that holds the exit's socket, read-only, at its own path.
    pub socket_dir: PathBuf,
    /// More files or folders, read-only.
    pub read_only: Vec<ReadOnlyAt>,
    /// The whole environment inside. Nothing else from the caller's environment goes in.
    pub env: Vec<(String, OsString)>,
    /// The program to run, as an absolute path inside the jail.
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

/// The project folder: where the jail shows it, and where its files come from on the host.
#[derive(Debug, Clone)]
pub struct Project {
    /// The folder's path inside the jail, which is also the working folder.
    pub inside: PathBuf,
    pub source: ProjectSource,
}

/// A host file or folder shown read-only inside the jail.
///
/// Its source follows the same rules as every host path, and its inside path the same rules as
/// every path inside. A source below the project's host source is refused: a plain folder
/// project shows that folder writable through the project anyway, so the read-only view would
/// protect nothing.
#[derive(Debug, Clone)]
pub struct ReadOnlyAt {
    /// The path on the host.
    pub source: PathBuf,
    /// The path inside the jail.
    pub inside: PathBuf,
}

/// The path at the same place inside as on the host.
impl From<PathBuf> for ReadOnlyAt {
    fn from(path: PathBuf) -> ReadOnlyAt {
        ReadOnlyAt {
            source: path.clone(),
            inside: path,
        }
    }
}

/// Where the project's files come from on the host.
///
/// This is the one place the project's source is chosen. The `.git` filter will add its view
/// here, so the jail binds the filter's mount and never the real folder.
#[derive(Debug, Clone)]
pub enum ProjectSource {
    /// The real folder, bound directly. The bot can then write the project's `.git`, which
    /// host tools run programs from. See the crate's docs.
    Folder(PathBuf),
}

impl ProjectSource {
    pub(crate) fn path(&self) -> &Path {
        match self {
            ProjectSource::Folder(path) => path,
        }
    }
}

/// A checked [`Spec`]. [`Jail::args`] turns it into bubblewrap's arguments.
#[derive(Debug, Clone)]
pub struct Jail {
    pub(crate) spec: Spec,
}

/// The system's own folders, read-only inside the jail. A path in this list that the host does
/// not have is skipped.
pub const SYSTEM: &[&str] = &["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64"];

impl Jail {
    /// Checks `spec` against the host, with `home` as the owner's home folder.
    ///
    /// Every path the jail binds must be absolute and canonical, byte for byte, and must exist as
    /// it is named; the project's source, the state and the socket folder must be folders. On the
    /// host and inside alike, no bound path may be `/`, `home` or a folder above it, may sit on,
    /// above or below a system folder, `/proc` or `/dev`, or may sit on or below another bound
    /// path. A host folder bound read-write may not be, or sit below, a folder that host programs
    /// trust: `/etc`, `/usr`, `/opt`, `/var` (but `/var/tmp`), `/run`, `/srv`, `/root`, `/boot`
    /// and the system folders.
    pub fn new(spec: Spec, home: &Path) -> Result<Jail, JailError> {
        let home = canonical(home, "home")?;
        folder(spec.project.source.path(), "project source")?;
        lexically_normal(&spec.project.inside, "project")?;
        folder(&spec.state, "state")?;
        folder(&spec.socket_dir, "socket folder")?;
        for path in &spec.read_only {
            canonical(&path.source, "read-only path")?;
            lexically_normal(&path.inside, "read-only path inside")?;
        }
        let (host, inside) = (host_paths(&spec), inside_paths(&spec));
        for bound in host.iter().chain(&inside) {
            outside_home_and_system(bound, &home)?;
        }
        for bound in &host {
            untrusted(bound)?;
        }
        apart(&host, |_, _| false)?;
        apart(&inside, |_, _| false)?;
        for path in &spec.read_only {
            no_socket(&path.source, "read-only path")?;
        }
        if !spec.program.is_absolute() {
            return Err(JailError::RelativeProgram(spec.program.clone()));
        }
        let mut names: Vec<&str> = Vec::new();
        for (name, value) in &spec.env {
            if name.is_empty() || name.contains(['=', '\0']) || names.contains(&name.as_str()) {
                return Err(JailError::BadEnvName(name.clone()));
            }
            if has_nul(value) {
                return Err(JailError::Nul(format!("the value of {name}")));
            }
            names.push(name);
        }
        if has_nul(spec.program.as_os_str()) {
            return Err(JailError::Nul("the program".into()));
        }
        if spec.args.iter().any(|arg| has_nul(arg)) {
            return Err(JailError::Nul("an argument".into()));
        }
        Ok(Jail { spec })
    }
}

/// Every path bound from the host, as the host sees it.
fn host_paths(spec: &Spec) -> Vec<Bound<'_>> {
    let mut bound = vec![
        Bound {
            what: "project source",
            path: spec.project.source.path(),
            writable: true,
        },
        Bound {
            what: "state",
            path: &spec.state,
            writable: true,
        },
        Bound {
            what: "socket folder",
            path: &spec.socket_dir,
            writable: false,
        },
    ];
    bound.extend(spec.read_only.iter().map(|path| Bound {
        what: "read-only path",
        path: &path.source,
        writable: false,
    }));
    bound
}

/// Every path bound inside the jail, as the jail sees it.
fn inside_paths(spec: &Spec) -> Vec<Bound<'_>> {
    let mut bound = host_paths(spec);
    bound[0].what = "project";
    bound[0].path = &spec.project.inside;
    for (bound, path) in bound[3..].iter_mut().zip(&spec.read_only) {
        bound.what = "read-only path inside";
        bound.path = &path.inside;
    }
    bound
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use super::{Jail, Project, ProjectSource, ReadOnlyAt, Spec};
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
        let error =
            check(&scratch, |s| s.read_only = vec![above.into()]).expect_err("same as project");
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
            let error =
                check(&scratch, |s| s.state = path.clone().into()).expect_err("not canonical");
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
}
