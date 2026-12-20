//! What a jail holds, and the checks that turn a [`Spec`] into a [`Jail`].

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

use crate::error::JailError;

/// Everything a jail holds. [`Jail::new`] checks it.
#[derive(Debug, Clone)]
pub struct Spec {
    /// The project folder, read-write.
    pub project: Project,
    /// The bot's state folder, read-write, at its own path.
    pub state: PathBuf,
    /// The folder that holds the exit's socket, read-only, at its own path.
    pub socket_dir: PathBuf,
    /// More files or folders, read-only, each at its own path.
    pub read_only: Vec<PathBuf>,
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

/// Mount points the jail makes itself. No named path may sit on or above one, or below one
/// other than `/tmp`.
const SPECIAL: &[&str] = &["/proc", "/dev", "/tmp"];

impl Jail {
    /// Checks `spec` against the host, with `home` as the owner's home folder.
    ///
    /// Every path the jail binds must be absolute and canonical, and must exist as it is named.
    /// No bound path may be `/`, `home` or a folder above it, may sit on, above or below a
    /// system folder, `/proc` or `/dev`, or may sit on or below another bound path.
    pub fn new(spec: Spec, home: &Path) -> Result<Jail, JailError> {
        let home = canonical(home, "home")?;
        canonical(spec.project.source.path(), "project source")?;
        lexically_normal(&spec.project.inside, "project")?;
        canonical(&spec.state, "state")?;
        canonical(&spec.socket_dir, "socket folder")?;
        for path in &spec.read_only {
            canonical(path, "read-only path")?;
        }
        for (what, path) in [
            ("project source", spec.project.source.path()),
            ("project", spec.project.inside.as_path()),
        ] {
            outside_home_and_system(what, path, &home)?;
        }
        let bound = bound_paths(&spec);
        for (what, path) in &bound {
            outside_home_and_system(what, path, &home)?;
        }
        for (i, (what, path)) in bound.iter().enumerate() {
            for (other_what, other) in &bound[i + 1..] {
                if path.starts_with(other) || other.starts_with(path) {
                    return Err(JailError::Nested {
                        path: path.to_path_buf(),
                        what,
                        other: other.to_path_buf(),
                        other_what,
                    });
                }
            }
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

    pub fn spec(&self) -> &Spec {
        &self.spec
    }
}

/// Every path bound inside the jail, as the jail sees it.
fn bound_paths(spec: &Spec) -> Vec<(&'static str, &Path)> {
    let mut bound = vec![
        ("project", spec.project.inside.as_path()),
        ("state", spec.state.as_path()),
        ("socket folder", spec.socket_dir.as_path()),
    ];
    bound.extend(
        spec.read_only
            .iter()
            .map(|p| ("read-only path", p.as_path())),
    );
    bound
}

fn outside_home_and_system(what: &'static str, path: &Path, home: &Path) -> Result<(), JailError> {
    if home.starts_with(path) {
        return Err(JailError::CoversHome {
            path: path.to_path_buf(),
            what,
        });
    }
    for special in SYSTEM.iter().chain(SPECIAL) {
        let special = Path::new(special);
        let below = path.starts_with(special) && special != Path::new("/tmp");
        if below || special.starts_with(path) {
            return Err(JailError::System {
                path: path.to_path_buf(),
                what,
            });
        }
    }
    Ok(())
}

/// Checks that `path` is absolute, exists, and is its own canonical form: no symlink, `.` or
/// `..` anywhere in it.
fn canonical(path: &Path, what: &'static str) -> Result<PathBuf, JailError> {
    lexically_normal(path, what)?;
    match std::fs::canonicalize(path) {
        Ok(found) if found == path => Ok(found),
        Ok(found) => Err(JailError::NotCanonical {
            path: path.to_path_buf(),
            what,
            canonical: Some(found),
        }),
        Err(source) => Err(JailError::Missing {
            path: path.to_path_buf(),
            what,
            source,
        }),
    }
}

fn lexically_normal(path: &Path, what: &'static str) -> Result<(), JailError> {
    let bytes = path.as_os_str().as_encoded_bytes();
    let normal = path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
        && (bytes == b"/" || !bytes.ends_with(b"/"))
        && !bytes.windows(2).any(|w| w == b"//");
    if normal && !has_nul(path.as_os_str()) {
        Ok(())
    } else {
        Err(JailError::NotCanonical {
            path: path.to_path_buf(),
            what,
            canonical: None,
        })
    }
}

fn has_nul(value: &OsStr) -> bool {
    value.as_encoded_bytes().contains(&0)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use super::{Jail, Project, ProjectSource, Spec};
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
            read_only: vec![scratch.file("tools/helper")],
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
            let error = check(&scratch, |s| s.read_only = vec![path.clone()]).expect_err("system");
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
        first.read_only = vec!["/tmp".into()];
        let error = Jail::new(first, &home).expect_err("tmp");
        assert!(
            matches!(
                error,
                JailError::System { .. } | JailError::CoversHome { .. }
            ),
            "{error}"
        );
        let mut second = spec(&scratch);
        second.read_only = vec!["/tmp".into()];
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
            ("exit/tool", |s, p| s.read_only = vec![p]),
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
        let error = check(&scratch, |s| s.read_only = vec![above]).expect_err("same as project");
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
}
