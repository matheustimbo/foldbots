//! The built web app, read whole into memory at the start. A request is looked up among the names
//! found then, so none can lead to another file.

use crate::http::SERVICE;
use crate::limits::Limits;
use hyper::body::Bytes;
use rustix::fs::{CWD, Dir, FileType, Mode, OFlags, Stat, fstat, openat};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

/// Folders inside folders. A build has one level.
const DEPTH: usize = 8;

/// What the page says when no one told it where the service is, and what the service puts there.
const NO_ADDRESS: &str = r#"<meta name="foldbots-service" content="" />"#;

/// The files of the web app, by the path a request names them with.
pub struct Web {
    files: HashMap<String, File>,
    index: File,
}

#[derive(Clone)]
pub(crate) struct File {
    pub bytes: Bytes,
    /// Its `Content-Type`.
    pub kind: &'static str,
    /// Its `Cache-Control`.
    pub cache: &'static str,
}

#[derive(Debug, thiserror::Error)]
pub enum WebError {
    #[error("{0} must be an absolute path, with no `..` in it")]
    NotAbsolute(PathBuf),
    #[error("{0}: {1}")]
    Io(PathBuf, io::Error),
    #[error("{0} {1}")]
    Unsafe(PathBuf, &'static str),
    #[error("{0} holds no index.html: name the folder the web app was built into")]
    NoIndex(PathBuf),
    #[error("{0} holds more than {1} files")]
    TooMany(PathBuf, usize),
    #[error("{0} holds more than {1} bytes")]
    TooLarge(PathBuf, usize),
}

impl Web {
    /// Reads the folder at `path`. It, all it holds, and every folder on the way to it must belong to
    /// this process's user or to root, and be closed to the writes of others. No link is followed,
    /// on the way or inside.
    pub fn read(path: &Path, limits: &Limits) -> Result<Self, WebError> {
        let mut reading = Reading {
            root: path,
            files: HashMap::new(),
            left: limits.web_bytes,
            limits,
        };
        let folder = open_folder(path)?;
        reading.folder(&folder, path, "/", DEPTH)?;
        let mut files = reading.files;
        let no_index = || WebError::NoIndex(path.to_owned());
        let index = files.get_mut("/index.html").ok_or_else(no_index)?;
        index.bytes = told_where(&index.bytes);
        Ok(Self {
            index: index.clone(),
            files,
        })
    }

    pub(crate) fn index(&self) -> &File {
        &self.index
    }

    pub(crate) fn file(&self, path: &str) -> Option<&File> {
        self.files.get(path)
    }
}

/// The page, told that the service is on its own host. A build that names a service keeps it.
fn told_where(page: &Bytes) -> Bytes {
    match std::str::from_utf8(page) {
        Ok(text) if text.contains(NO_ADDRESS) => {
            let told = NO_ADDRESS.replace(r#"content="""#, &format!(r#"content="{SERVICE}""#));
            text.replacen(NO_ADDRESS, &told, 1).into()
        }
        _ => page.clone(),
    }
}

/// Opens the folder at `path` from the root down, one name at a time, each through the handle of the
/// one before. So each was judged through folders already known to stay put.
fn open_folder(path: &Path) -> Result<OwnedFd, WebError> {
    let mut names = vec![];
    for (n, part) in path.components().enumerate() {
        match part {
            Component::RootDir if n == 0 => {}
            Component::Normal(name) if n > 0 => names.push(name),
            _ => return Err(WebError::NotAbsolute(path.to_owned())),
        }
    }
    if !path.is_absolute() {
        return Err(WebError::NotAbsolute(path.to_owned()));
    }
    let mut names = names.into_iter().peekable();
    let mut at = PathBuf::from("/");
    let (mut folder, found) = open(CWD, OsStr::new("/"), &at)?;
    judge(&at, &found, names.peek().is_some())?;
    while let Some(name) = names.next() {
        at.push(name);
        let (next, found) = open(&folder, name, &at)?;
        judge(&at, &found, names.peek().is_some())?;
        if FileType::from_raw_mode(found.st_mode) != FileType::Directory {
            return Err(WebError::Unsafe(at, "is not a folder"));
        }
        folder = next;
    }
    Ok(folder)
}

fn open(at: impl AsFd, name: &OsStr, path: &Path) -> Result<(OwnedFd, Stat), WebError> {
    let flags =
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let failed = |e: rustix::io::Errno| match e {
        rustix::io::Errno::LOOP => {
            WebError::Unsafe(path.to_owned(), "is a link: name what it leads to")
        }
        e => WebError::Io(path.to_owned(), e.into()),
    };
    let file = openat(at, name, flags, Mode::empty()).map_err(failed)?;
    let found = fstat(&file).map_err(failed)?;
    Ok((file, found))
}

/// In a sticky folder on the way, such as `/tmp`, only its owner can replace an entry, and the next
/// step judges that owner.
fn judge(path: &Path, found: &Stat, on_the_way: bool) -> Result<(), WebError> {
    let mode = Mode::from_raw_mode(found.st_mode);
    let why = if found.st_uid != rustix::process::geteuid().as_raw() && found.st_uid != 0 {
        "belongs to another user"
    } else if mode.intersects(Mode::WGRP | Mode::WOTH) && !(on_the_way && mode.contains(Mode::SVTX))
    {
        "can be written by other users (chmod go-w)"
    } else {
        return Ok(());
    };
    Err(WebError::Unsafe(path.to_owned(), why))
}

struct Reading<'a> {
    root: &'a Path,
    files: HashMap<String, File>,
    /// Bytes the files still to come may hold.
    left: usize,
    limits: &'a Limits,
}

impl Reading<'_> {
    /// Reads what `folder` holds. `asked` is what a request names it with, a slash at the end.
    fn folder(
        &mut self,
        folder: &OwnedFd,
        path: &Path,
        asked: &str,
        depth: usize,
    ) -> Result<(), WebError> {
        let failed = |e: rustix::io::Errno| WebError::Io(path.to_owned(), e.into());
        for entry in Dir::read_from(folder).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            let path = path.join(name);
            // A path of a request comes as it was sent, so a name it would have to escape is one it
            // never finds.
            let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
            let Some(name) = name.to_str().filter(|name| name.bytes().all(plain)) else {
                let why = "has a name with more than letters, digits, and - . _ ~ in it";
                return Err(WebError::Unsafe(path, why));
            };
            let (file, found) = open(folder, OsStr::new(name), &path)?;
            judge(&path, &found, false)?;
            let asked = format!("{asked}{name}");
            match FileType::from_raw_mode(found.st_mode) {
                FileType::Directory if depth == 0 => {
                    return Err(WebError::Unsafe(path, "lies too deep"));
                }
                FileType::Directory => {
                    self.folder(&file, &path, &format!("{asked}/"), depth - 1)?;
                }
                FileType::RegularFile => self.file(file, &path, asked)?,
                _ => return Err(WebError::Unsafe(path, "is neither a file nor a folder")),
            }
        }
        Ok(())
    }

    fn file(&mut self, file: OwnedFd, path: &Path, asked: String) -> Result<(), WebError> {
        let Limits {
            web_files,
            web_bytes,
            ..
        } = *self.limits;
        if self.files.len() == web_files {
            return Err(WebError::TooMany(self.root.to_owned(), web_files));
        }
        let mut bytes = vec![];
        std::fs::File::from(file)
            .take(self.left as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| WebError::Io(path.to_owned(), e))?;
        self.left = self
            .left
            .checked_sub(bytes.len())
            .ok_or_else(|| WebError::TooLarge(self.root.to_owned(), web_bytes))?;
        let file = File {
            bytes: bytes.into(),
            kind: kind(&asked),
            cache: cache(&asked),
        };
        self.files.insert(asked, file);
        Ok(())
    }
}

/// The `Content-Type` of a file. Browsers are told to take it at its word.
fn kind(asked: &str) -> &'static str {
    match asked.rsplit_once('.').map_or("", |(_, end)| end) {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "txt" | "md" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// The `Cache-Control` of a file. One whose name carries the hash of its content never changes: the
/// build puts those in `assets`, as `<name>-<8 characters of base64url>.<ending>`. A name counts only
/// with a capital among the eight, as 98 in 100 hashes have, so that no word passes for one. One
/// taken for a plain name is only asked for again.
fn cache(asked: &str) -> &'static str {
    let hashed = asked
        .strip_prefix("/assets/")
        .and_then(|name| name.rsplit_once('.'))
        .and_then(|(stem, _)| stem.split_at_checked(stem.len().checked_sub(9)?))
        .and_then(|(_, end)| end.strip_prefix('-'))
        .is_some_and(|hash| hash.bytes().any(|b| b.is_ascii_uppercase()));
    if asked == "/index.html" {
        "no-store"
    } else if hashed {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{PermissionsExt, symlink};

    /// A small build, in a folder with no link on the way.
    fn build() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("a folder");
        let web = fs::canonicalize(dir.path()).expect("there").join("web");
        fs::create_dir_all(web.join("assets")).expect("made");
        write(&web.join("index.html"), "<html>");
        write(&web.join("assets/index-8lZb2NOX.js"), "1");
        for folder in [&web, &web.join("assets")] {
            chmod(folder, 0o755);
        }
        (dir, web)
    }

    fn write(path: &Path, text: impl AsRef<[u8]>) {
        fs::write(path, text).expect("written");
        chmod(path, 0o644);
    }

    fn chmod(path: &Path, mode: u32) {
        fs::set_permissions(path, Permissions::from_mode(mode)).expect("chmod");
    }

    fn read(path: &Path) -> Result<Web, WebError> {
        Web::read(path, &Limits::default())
    }

    /// Why a folder is not taken.
    fn refused(path: &Path) -> String {
        read(path).err().expect("it was taken").to_string()
    }

    #[test]
    fn a_build_is_read_whole_and_by_its_names_alone() {
        let (_dir, web) = build();
        let read = read(&web).expect("a build");
        let mut names: Vec<_> = read.files.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["/assets/index-8lZb2NOX.js", "/index.html"]);
        assert_eq!(&read.index().bytes[..], b"<html>");
    }

    #[test]
    fn a_folder_others_can_write_is_refused_at_every_level() {
        let (_dir, web) = build();
        let above = web.parent().expect("a folder").to_owned();
        for at in ["", "assets", "index.html", "assets/index-8lZb2NOX.js"] {
            let at = if at.is_empty() {
                web.clone()
            } else {
                web.join(at)
            };
            let mode = fs::metadata(&at).expect("there").permissions().mode() & 0o777;
            // The sticky bit saves only a folder on the way.
            for bit in [0o020, 0o002, 0o1002] {
                chmod(&at, mode | bit);
                let why = refused(&web);
                assert!(why.contains("written by other users"), "{at:?}: {why}");
            }
            chmod(&at, mode);
        }
        chmod(&above, 0o777);
        assert!(refused(&web).contains("written by other users"));
        chmod(&above, 0o1777);
        read(&web).expect("no one else can replace an entry of a sticky folder");
    }

    #[test]
    fn a_link_is_never_followed() {
        let (_dir, web) = build();
        let above = web.parent().expect("a folder").to_owned();
        symlink(&web, above.join("link")).expect("link");
        symlink(&above, above.join("up")).expect("link");
        assert!(refused(&above.join("link")).contains("is a link"));
        assert!(refused(&above.join("up/web")).contains("is a link"));
        for to in [above.join("secret"), web.join("index.html"), above.clone()] {
            write(&above.join("secret"), "s");
            let link = web.join("assets/a.txt");
            symlink(to, &link).expect("link");
            assert!(refused(&web).contains("is a link"));
            fs::remove_file(link).expect("removed");
        }
        read(&web).expect("a build again");
    }

    #[test]
    fn what_is_no_build_is_refused_with_the_reason() {
        let (_dir, web) = build();
        for bad in ["web", "", "/a/../b"] {
            assert!(refused(Path::new(bad)).contains("absolute"), "{bad}");
        }
        assert!(refused(&web.join("index.html")).contains("is not a folder"));
        assert!(refused(&web.join("nothing")).contains("No such file"));
        write(&web.join("a b.js"), "1");
        assert!(refused(&web).contains("has a name with more"));
        fs::remove_file(web.join("a b.js")).expect("removed");
        let socket = std::os::unix::net::UnixListener::bind(web.join("s")).expect("bound");
        read(&web).err().expect("a socket is no file");
        drop(socket);
        fs::remove_file(web.join("s")).expect("removed");
        let deep = web.join("1/2/3/4/5/6/7/8/9");
        fs::create_dir_all(&deep).expect("made");
        let mut at = web.join("1");
        for n in 2..=9 {
            chmod(&at, 0o755);
            at.push(n.to_string());
        }
        chmod(&at, 0o755);
        assert!(refused(&web).contains("too deep"));
        fs::remove_dir(&deep).expect("removed");
        read(&web).expect("eight are not too many");
        fs::remove_file(web.join("index.html")).expect("removed");
        assert!(refused(&web).contains("no index.html"));
    }

    #[test]
    fn a_build_holds_512_files_and_16_mib_and_not_one_more() {
        let (_dir, web) = build();
        for n in 2..512 {
            write(&web.join(format!("{n}.txt")), "");
        }
        assert_eq!(read(&web).expect("512 files").files.len(), 512);
        write(&web.join("one-more.txt"), "");
        assert!(refused(&web).contains("more than 512 files"));
        fs::remove_file(web.join("one-more.txt")).expect("removed");

        let rest = (16 << 20) - "<html>1".len();
        write(&web.join("2.txt"), vec![b'a'; rest]);
        read(&web).expect("16 MiB");
        write(&web.join("2.txt"), vec![b'a'; rest + 1]);
        assert!(refused(&web).contains("more than 16777216 bytes"));
    }

    #[test]
    fn the_page_is_told_where_the_service_is_unless_it_knows() {
        let page = |address: &str| {
            let meta = format!(r#"<meta name="foldbots-service" content="{address}" />"#);
            Bytes::from(format!("<head>{meta}</head>"))
        };
        assert_eq!(told_where(&page("")), page("/service"));
        assert_eq!(told_where(&page("/other")), page("/other"));
    }

    #[test]
    fn only_a_name_with_a_hash_is_cached_for_good() {
        let good = "public, max-age=31536000, immutable";
        for (name, cached) in [
            ("/assets/index-8lZb2NOX.js", good),
            ("/assets/geist-mono-latin-wght-normal-XN7g48iV.woff2", good),
            ("/assets/figtree-latin-600-normal-BM_oTo4n.woff", good),
            ("/assets/a-Gbh-3PTk.woff", good),
            ("/index-8lZb2NOX.js", "no-cache"),
            ("/assets/my-document.js", "no-cache"),
            ("/assets/release-20261222.js", "no-cache"),
            ("/assets/X.js", "no-cache"),
            ("/licenses/OFL.txt", "no-cache"),
            ("/index.html", "no-store"),
        ] {
            assert_eq!(cache(name), cached, "{name}");
        }
    }
}
