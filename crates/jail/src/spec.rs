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
/// The `.git` filter needs exactly that case: the owner's `objects` folder, below the project,
/// shown read-only elsewhere. A [`ProjectSource`] that lifts the refusal for it must hold two
/// things: its view of the project does not show that folder writable anywhere, and the read-only
/// path's inside path is below nothing the jail binds writable.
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
    /// it is named; the project's source, the state and the socket folder must be folders. On the
    /// host and inside alike, no bound path may be `/`, `home` or a folder above it, may sit on,
    /// above or below a system folder, `/proc` or `/dev`, or may sit on or below another bound
    /// path. No host path may be `/var/tmp` itself. A host folder bound read-write may not be, or
    /// sit below, a folder that host programs trust: `/etc`, `/usr`, `/bin`, `/sbin`, `/lib`,
    /// `/lib32`, `/lib64`, `/libx32`, `/opt`, `/var` (but below `/var/tmp`), `/run` (but on a
    /// disk in `/run/media/<user>/<disk>`), `/sys`, `/proc`, `/dev`, `/boot`, `/efi`, `/root`,
    /// `/srv`, `/nix` and `/snap`; nor be `/mnt`, `/media`, `/run/media` or a folder in them
    /// above a disk (`/mnt/<disk>`, `/media/<user>/<disk>`); nor be, sit below or hold a place in
    /// `home` where a write is a known way to run code as the owner or take the owner's
    /// credentials, such as `~/.ssh`, `~/.config`, `~/.local`, `~/bin`, `~/.cargo`, a shell's
    /// startup files or `~/.t3/userdata` (the whole list is `IN_HOME` in `paths.rs`). A dot
    /// folder in `home` that the list does not name, such as `~/.t3/worktrees`, is allowed. This
    /// is a deny list of known places, not a complete one: choosing the project is the caller's
    /// duty. The project's source, the state and each read-only path may not be a socket or
    /// hold one at their top level, directly or through a symlink.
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
            not_shared(bound)?;
            untrusted(bound, &home)?;
        }
        apart(&host, |_, _| false)?;
        apart(&inside, |_, _| false)?;
        // The socket folder holds the exit's socket: it is there to be reached.
        no_socket(spec.project.source.path(), "project source")?;
        no_socket(&spec.state, "state")?;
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
        let system = system::read()?;
        Ok(Jail { spec, system })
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
mod tests;
