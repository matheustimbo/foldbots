//! What a jail holds, and the checks that turn a [`Spec`] into a [`Jail`].

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::error::JailError;
use crate::paths::{
    Bound, apart, canonical, folder, has_nul, lexically_normal, no_socket, not_shared,
    outside_home_and_system, untrusted,
};
use crate::system::{self, SystemMount};

/// Everything a jail holds. [`Jail::new`] checks it.
///
/// Its `Debug` names the environment's variables and hides their values.
#[derive(Clone)]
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
    /// The program's arguments. They and the program stay on bubblewrap's command line on the
    /// host, so they hold no secret: values go in `env`.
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
///
/// [`ProjectSource::View`] lifts the refusal for one place only: a source in or below the
/// project's own `.git` folder, such as the owner's `objects`. See [`View`] for why that holds.
/// The inside path is still held to every rule inside, so it is below nothing the jail binds
/// writable.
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
/// This is the one place the project's source is chosen.
#[derive(Debug, Clone)]
pub enum ProjectSource {
    /// The real folder, bound directly. The bot can then write the project's `.git`, which
    /// host tools run programs from. See the crate's docs.
    Folder(PathBuf),
    /// The `.git` filter's view of the project, bound in place of the real folder.
    View(View),
}

/// The `.git` filter's view: its mount, and the two folders it shows there.
///
/// The jail binds `mount`, and holds all three folders to the rules of a host folder bound
/// read-write, since the bot writes both backing folders through the mount: each must be a
/// canonical folder, apart from the home folder, the system folders, the folders host programs
/// trust, and every other path the jail names.
///
/// One exception: a [`Spec::read_only`] source in or below `<project>/.git` may sit below the
/// project. The filter shows the bot's git directory at `.git`, never the project's own, and
/// never follows a symlink, so nothing below `<project>/.git` is reachable through the mount,
/// for reading or for writing. A hard link from the mount to such a file would need a path to
/// it in the same mount, and the read-only bind is another mount (`EXDEV`). So the read-only bind
/// is the only way in. The filter refuses to start when the bot's git directory or the mount
/// point is, holds or lies inside the project's own git directory, so `git` here cannot be the
/// project's `.git`. Any other folder below the project shows writable through the mount, and
/// stays refused.
#[derive(Debug, Clone)]
pub struct View {
    /// Where the filter is mounted, in the mount namespace bubblewrap starts in. On the host it is
    /// an empty folder.
    pub mount: PathBuf,
    /// The owner's project folder, which the filter shows without its `.git`.
    pub project: PathBuf,
    /// The bot's git directory, which the filter shows as `.git`.
    pub git: PathBuf,
}

impl ProjectSource {
    /// The folder bubblewrap binds as the project.
    pub(crate) fn path(&self) -> &Path {
        match self {
            ProjectSource::Folder(path) => path,
            ProjectSource::View(view) => &view.mount,
        }
    }

    /// Every host folder the bot writes through the project.
    fn host(&self) -> Vec<Bound<'_>> {
        let writable = |what, path| Bound {
            what,
            path,
            writable: true,
        };
        match self {
            ProjectSource::Folder(path) => vec![writable("project source", path)],
            ProjectSource::View(view) => vec![
                writable("filter's mount point", &view.mount),
                writable("project source", &view.project),
                writable("bot's git directory", &view.git),
            ],
        }
    }

    /// Whether `read_only`, a read-only source, may sit below `project`, a host folder of this
    /// source. Only a view allows it, and only for its project's own `.git`. See [`View`].
    fn hides(&self, read_only: &Bound, project: &Bound) -> bool {
        let ProjectSource::View(view) = self else {
            return false;
        };
        !read_only.writable
            && read_only.what == READ_ONLY
            && project.path == view.project
            && read_only.path.starts_with(view.project.join(".git"))
    }
}

/// A checked [`Spec`]. [`Jail::args`] turns it into bubblewrap's arguments.
///
/// Its `Debug` hides the environment's values, as [`Spec`]'s does.
#[derive(Debug, Clone)]
pub struct Jail {
    pub(crate) spec: Spec,
    pub(crate) system: Vec<SystemMount>,
}

impl fmt::Debug for Spec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("Spec")
            .field("project", &self.project)
            .field("state", &self.state)
            .field("socket_dir", &self.socket_dir)
            .field("read_only", &self.read_only)
            .field("env", &format_args!("{names:?} (values hidden)"))
            .field("program", &self.program)
            .field("args", &self.args)
            .finish()
    }
}

impl Jail {
    /// Checks `spec` against the host, with `home` as the owner's home folder.
    ///
    /// Every path the jail binds must be absolute and canonical, byte for byte, and must exist as
    /// it is named; the project's source (for a [`View`], its mount point and both folders it
    /// shows), the state and the socket folder must be folders. On the host and inside alike, no
    /// bound path may be `/`, `home` or a folder above it, may sit on, above or below a system
    /// folder, `/proc` or `/dev`, or may sit on or below another bound path, but for the one case
    /// [`View`] allows. No host path may be `/var/tmp` itself. A host folder bound read-write may
    /// not be, or sit below, a folder that host programs trust: `/etc`, `/usr`, `/bin`, `/sbin`,
    /// `/lib`, `/lib32`, `/lib64`, `/libx32`, `/opt`, `/var` (but below `/var/tmp`), `/run` (but
    /// on a disk in `/run/media/<user>/<disk>`), `/sys`, `/proc`, `/dev`, `/boot`, `/efi`,
    /// `/root`, `/srv`, `/nix` and `/snap`; nor be `/mnt`, `/media`, `/run/media` or a folder in
    /// them above a disk (`/mnt/<disk>`, `/media/<user>/<disk>`); nor be, sit below or hold a
    /// place in `home` where a write is a known way to run code as the owner or take the owner's
    /// credentials, such as `~/.ssh`, `~/.config`, `~/.local`, `~/bin`, `~/.cargo`, a shell's
    /// startup files or `~/.t3/userdata` (the whole list is `IN_HOME` in `paths.rs`). A dot
    /// folder in `home` that the list does not name, such as `~/.t3/worktrees`, is allowed. This
    /// is a deny list of known places, not a complete one: choosing the project is the caller's
    /// duty. The project's source, the state and each read-only path may not be a socket or
    /// hold one at their top level, directly or through a symlink.
    pub fn new(spec: Spec, home: &Path) -> Result<Jail, JailError> {
        Jail::judge(spec, home, |_| false)
    }

    /// Whether [`Jail::new`] would take `spec` at the launch, for a caller that asks before it: a
    /// [`View`]'s mount point and git directory may be missing, each then judged by its name and
    /// the folder that will hold it. Only a name that is not there is missing: one that cannot be
    /// looked at is refused. Every other rule is the same one. It makes nothing on disk and gives
    /// no [`Jail`]: only [`Jail::new`] does, and it needs both folders.
    pub fn before_view(spec: Spec, home: &Path) -> Result<(), JailError> {
        let made_later: Vec<PathBuf> = match &spec.project.source {
            ProjectSource::Folder(_) => Vec::new(),
            ProjectSource::View(view) => [&view.mount, &view.git]
                .into_iter()
                .filter(|path| {
                    std::fs::symlink_metadata(path)
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                })
                .cloned()
                .collect(),
        };
        Jail::judge(spec, home, |path| made_later.iter().any(|p| p == path)).map(drop)
    }

    fn judge(
        spec: Spec,
        home: &Path,
        made_later: impl Fn(&Path) -> bool,
    ) -> Result<Jail, JailError> {
        let home = canonical(home, "home")?;
        for bound in spec.project.source.host() {
            if made_later(bound.path) {
                lexically_normal(bound.path, bound.what)?;
                folder(bound.path.parent().unwrap_or(bound.path), bound.what)?;
            } else {
                folder(bound.path, bound.what)?;
            }
        }
        lexically_normal(&spec.project.inside, "project")?;
        folder(&spec.state, "state")?;
        folder(&spec.socket_dir, "socket folder")?;
        for path in &spec.read_only {
            canonical(&path.source, READ_ONLY)?;
            lexically_normal(&path.inside, "read-only path inside")?;
        }
        let (host, inside) = (host_paths(&spec), inside_paths(&spec));
        for bound in host.iter().chain(&inside) {
            outside_home_and_system(bound, &home)?;
        }
        for bound in &host {
            not_shared(bound)?;
            untrusted(bound, &home)?;
        }
        apart(&host, |one, other| spec.project.source.hides(one, other))?;
        apart(&inside, |_, _| false)?;
        // The socket folder holds the exit's socket: it is there to be reached.
        for bound in spec.project.source.host() {
            if !made_later(bound.path) {
                no_socket(bound.path, bound.what)?;
            }
        }
        no_socket(&spec.state, "state")?;
        for path in &spec.read_only {
            no_socket(&path.source, READ_ONLY)?;
        }
        if !spec.program.is_absolute() {
            return Err(JailError::RelativeProgram(spec.program.clone()));
        }
        check_env(&spec.env)?;
        if has_nul(spec.program.as_os_str()) {
            return Err(JailError::Nul("the program".into()));
        }
        if spec.args.iter().any(|arg| has_nul(arg)) {
            return Err(JailError::Nul("an argument".into()));
        }
        let system = system::read()?;
        Ok(Jail { spec, system })
    }
}

/// The environment's rule, as [`Jail::new`] applies it: each name not empty, without `=` or a
/// NUL, and given once; no value with a NUL. Callers that write a jail's environment ahead of
/// time judge it with this same rule.
pub fn check_env(env: &[(String, OsString)]) -> Result<(), JailError> {
    let mut names: Vec<&str> = Vec::new();
    for (name, value) in env {
        if name.is_empty() || name.contains(['=', '\0']) || names.contains(&name.as_str()) {
            return Err(JailError::BadEnvName(name.clone()));
        }
        if has_nul(value) {
            return Err(JailError::Nul(format!("the value of {name}")));
        }
        names.push(name);
    }
    Ok(())
}

/// What a read-only path is called in errors, and how [`ProjectSource::hides`] knows one.
const READ_ONLY: &str = "read-only path";

/// Every path bound from the host, as the host sees it, and every host folder the bot writes
/// through the project.
fn host_paths(spec: &Spec) -> Vec<Bound<'_>> {
    let mut bound = spec.project.source.host();
    bound.extend(fixed(spec));
    bound.extend(spec.read_only.iter().map(|path| Bound {
        what: READ_ONLY,
        path: &path.source,
        writable: false,
    }));
    bound
}

/// Every path bound inside the jail, as the jail sees it.
fn inside_paths(spec: &Spec) -> Vec<Bound<'_>> {
    let mut bound = vec![Bound {
        what: "project",
        path: &spec.project.inside,
        writable: true,
    }];
    bound.extend(fixed(spec));
    bound.extend(spec.read_only.iter().map(|path| Bound {
        what: "read-only path inside",
        path: &path.inside,
        writable: false,
    }));
    bound
}

/// The folders bound at the same path on both sides.
fn fixed(spec: &Spec) -> [Bound<'_>; 2] {
    [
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
    ]
}

#[cfg(test)]
mod tests;
