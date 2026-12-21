use std::fmt;
use std::path::PathBuf;

/// Why a [`Spec`](crate::Spec) does not make a [`Jail`](crate::Jail).
#[derive(Debug)]
pub enum JailError {
    /// A path is relative, has `.`, `..` or a symlink in it, or is not spelled as the host
    /// resolves it.
    NotCanonical {
        path: PathBuf,
        what: &'static str,
        canonical: Option<PathBuf>,
    },
    /// A path that must exist does not, or cannot be resolved.
    Missing {
        path: PathBuf,
        what: &'static str,
        source: std::io::Error,
    },
    /// A path is the home folder, a folder above it, or `/`.
    CoversHome { path: PathBuf, what: &'static str },
    /// A path sits on, above or below a folder the jail mounts itself.
    System { path: PathBuf, what: &'static str },
    /// A folder the jail binds is not a folder.
    NotADirectory { path: PathBuf, what: &'static str },
    /// A folder the jail binds read-write is, or sits below, one that host programs trust.
    Trusted { path: PathBuf, what: &'static str },
    /// A bound path is a socket or holds one at its top level, and read-only does not stop a
    /// connection.
    HoldsSocket { path: PathBuf, what: &'static str },
    /// A path is `/var/tmp` itself, a folder every user of the host writes.
    Shared { path: PathBuf, what: &'static str },
    /// One bound path sits on or below another.
    Nested {
        path: PathBuf,
        what: &'static str,
        other: PathBuf,
        other_what: &'static str,
    },
    /// The program is not an absolute path.
    RelativeProgram(PathBuf),
    /// An environment variable's name is empty, holds `=` or NUL, or comes twice.
    BadEnvName(String),
    /// A value would be cut at a NUL byte.
    Nul(String),
}

impl fmt::Display for JailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JailError::NotCanonical {
                path,
                what,
                canonical: Some(canonical),
            } => write!(
                f,
                "the {what} {} is not canonical: it resolves to {}",
                path.display(),
                canonical.display()
            ),
            JailError::NotCanonical { path, what, .. } => write!(
                f,
                "the {what} {} must be absolute, with no `.`, `..` or repeated `/`",
                path.display()
            ),
            JailError::Missing { path, what, source } => {
                write!(
                    f,
                    "the {what} {} cannot be resolved: {source}",
                    path.display()
                )
            }
            JailError::CoversHome { path, what } => write!(
                f,
                "the {what} {} is the home folder, `/`, or a folder above the home folder",
                path.display()
            ),
            JailError::System { path, what } => write!(
                f,
                "the {what} {} sits on, above or below a folder the jail mounts itself",
                path.display()
            ),
            JailError::NotADirectory { path, what } => {
                write!(f, "the {what} {} is not a folder", path.display())
            }
            JailError::Trusted { path, what } => write!(
                f,
                "the {what} {} would be writable, and host programs trust it or a folder above it",
                path.display()
            ),
            JailError::HoldsSocket { path, what } => write!(
                f,
                "the {what} {} is or holds a socket, which a bind leaves open even read-only",
                path.display()
            ),
            JailError::Shared { path, what } => write!(
                f,
                "the {what} {} is a folder every user of the host writes; name a folder below it",
                path.display()
            ),
            JailError::Nested {
                path,
                what,
                other,
                other_what,
            } => write!(
                f,
                "the {what} {} and the {other_what} {} sit one inside the other",
                path.display(),
                other.display()
            ),
            JailError::RelativeProgram(program) => write!(
                f,
                "the program {} must be an absolute path inside the jail",
                program.display()
            ),
            JailError::BadEnvName(name) => write!(
                f,
                "the environment variable name {name:?} is empty, holds `=` or NUL, or comes twice"
            ),
            JailError::Nul(what) => write!(f, "{what} holds a NUL byte"),
        }
    }
}

impl std::error::Error for JailError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            JailError::Missing { source, .. } => Some(source),
            _ => None,
        }
    }
}
