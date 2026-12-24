//! The built web app, read whole at the start. A request is looked up among the names found then, so
//! none can lead to another file.
//!
//! A build of up to `web_held` bytes stays in memory. Of a larger one, as Flutter makes, only the page
//! does. Its other files are read again from the disk for each request, by the names found at the start
//! and through the handle of the folder judged then, and each must still be the file that was read then.
//!
//! A build may bring its files compressed. `<file>.<h>.br` and `<file>.<h>.gz` are forms of `<file>` when
//! `<h>` is the first 16 hexadecimal digits of the SHA-256 of what `<file>` holds. So one that an earlier
//! build left there is a form of nothing.

use crate::http::SERVICE;
use crate::limits::Limits;
use hyper::body::Bytes;
use hyper::header::HeaderValue;
use rustix::fs::{CWD, Dir, FileType, Mode, OFlags, Stat, fstat, openat};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt::Write;
use std::io::{self, Read};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Folders inside folders. A build has one level.
const DEPTH: usize = 8;

/// What the page says when no one told it where the service is, and what the service puts there.
const NO_ADDRESS: &str = r#"<meta name="foldbots-service" content="" />"#;

/// Where a page says that its program puts styles in it, and the service the nonce that lets it.
const NO_NONCE: &str = r#"<meta name="foldbots-nonce" content="" />"#;

/// How the page names a manifest.
const MANIFEST: &str = r#"rel="manifest""#;

const INDEX: &str = "/index.html";

/// The most bytes of a file read from the disk at once, which is what a connection holds of it.
const READ: usize = 64 << 10;

/// The files of the web app, by the path a request names them with.
pub struct Web {
    files: HashMap<String, File>,
    index: File,
    needs: Needs,
}

#[derive(Clone)]
pub(crate) struct File {
    /// Its `Content-Type`.
    pub kind: &'static str,
    /// Its `Cache-Control`.
    pub cache: &'static str,
    pub plain: Form,
    /// The same compressed, the smaller coding first.
    pub coded: Vec<(Coding, Form)>,
    /// Where in the page the nonce goes, a new one each time it is sent.
    pub nonce_at: Option<usize>,
}

/// One way to send a file.
#[derive(Clone)]
pub(crate) struct Form {
    pub body: Body,
    /// Its `ETag`: the SHA-256 of the file, and the coding of a compressed form. Two builds that hold the
    /// same file give it the same. The page has none, since the service writes in it and no one keeps it.
    pub tag: Option<HeaderValue>,
}

#[derive(Clone)]
pub(crate) enum Body {
    Held(Bytes),
    OnDisk(Arc<Placed>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Coding {
    Brotli,
    Gzip,
}

impl Coding {
    /// The smaller first.
    const ALL: [Self; 2] = [Self::Brotli, Self::Gzip];

    /// Its name in HTTP.
    pub fn name(self) -> &'static str {
        match self {
            Self::Brotli => "br",
            Self::Gzip => "gzip",
        }
    }

    fn ending(self) -> &'static str {
        match self {
            Self::Brotli => "br",
            Self::Gzip => "gz",
        }
    }
}

/// What the page must be let do beyond what every page of ours may.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Needs {
    /// The build has WebAssembly, which a browser compiles only for a page that may.
    pub wasm: bool,
    /// The page names a manifest.
    pub manifest: bool,
}

/// A file of a build that is read from the disk when it is asked for.
pub(crate) struct Placed {
    folder: Arc<OwnedFd>,
    /// The way from the folder, a slash before each name.
    asked: String,
    seen: Seen,
}

/// Which file it was at the start. Another in its place is another inode. A write changes both times, and
/// whoever puts the first back changes the second, which nobody sets.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Seen {
    device: u64,
    inode: u64,
    size: u64,
    written: (i64, i64),
    changed: (i64, i64),
}

impl Seen {
    #[allow(clippy::unnecessary_cast)] // The types of the fields differ by system.
    fn of(found: &Stat) -> Self {
        Self {
            device: found.st_dev as u64,
            inode: found.st_ino as u64,
            size: found.st_size as u64,
            written: (found.st_mtime as i64, found.st_mtime_nsec as i64),
            changed: (found.st_ctime as i64, found.st_ctime_nsec as i64),
        }
    }
}

impl Placed {
    /// Reads all of it, for the SHA-256 in hexadecimal digits, and keeps the bytes when it `holds` them.
    fn read(&self, root: &Path, holds: bool) -> Result<(String, Option<Bytes>), WebError> {
        let failed = |e| WebError::Io(root.join(&self.asked[1..]), e);
        let mut opened = self.open()?;
        let mut hash = Sha256::new();
        let mut held = holds.then(Vec::new);
        while opened.left() > 0 {
            let piece = opened.read().map_err(failed)?;
            hash.update(&piece);
            if let Some(held) = &mut held {
                held.extend_from_slice(&piece);
            }
        }
        let mut sum = String::new();
        for byte in hash.finalize() {
            write!(sum, "{byte:02x}").unwrap_or_else(|_| unreachable!("a string takes all"));
        }
        Ok((sum, held.map(Bytes::from)))
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(&self.asked)
    }

    /// Opens it, if it is still the file it was. This waits for the disk.
    pub fn open(&self) -> Result<Opened, WebError> {
        let at = self.path();
        let mut folder: Option<OwnedFd> = None;
        for name in self.asked.split('/').skip(1) {
            let from = folder.as_ref().unwrap_or(&self.folder);
            let (next, found) = open(from, OsStr::new(name), &at)?;
            judge(&at, &found, false)?;
            folder = Some(next);
        }
        let file = folder.unwrap_or_else(|| unreachable!("a path has a name"));
        let opened = Opened {
            file: file.into(),
            seen: self.seen,
            left: self.seen.size,
        };
        if opened
            .is_the_same()
            .map_err(|e| WebError::Io(at.clone(), e))?
        {
            Ok(opened)
        } else {
            Err(WebError::Unsafe(at, "changed since the service started"))
        }
    }
}

/// A file on its way from the disk.
pub(crate) struct Opened {
    file: std::fs::File,
    seen: Seen,
    left: u64,
}

impl Opened {
    /// Bytes still to be read.
    pub fn left(&self) -> u64 {
        self.left
    }

    fn is_the_same(&self) -> io::Result<bool> {
        Ok(Seen::of(&fstat(&self.file)?) == self.seen)
    }

    /// The next bytes, none at the end. The last ones come only from a file that did not change
    /// meanwhile, so nobody gets a whole file that is a part of one and a part of another. This waits
    /// for the disk.
    pub fn read(&mut self) -> io::Result<Bytes> {
        let mut piece = vec![0; usize::try_from(self.left).map_or(READ, |left| left.min(READ))];
        self.file.read_exact(&mut piece)?;
        self.left -= piece.len() as u64;
        if self.left == 0 && !self.is_the_same()? {
            let why = "the file changed on its way";
            return Err(io::Error::new(io::ErrorKind::InvalidData, why));
        }
        Ok(piece.into())
    }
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

impl WebError {
    /// Of a file that was there at the start: whether it may be read later as it was, as when the process has
    /// too many files open. Any other reason stays until the service starts again.
    pub(crate) fn may_pass(&self) -> bool {
        use io::ErrorKind::{
            InvalidData, NotADirectory, NotFound, PermissionDenied, UnexpectedEof,
        };
        let Self::Io(_, error) = self else {
            return false;
        };
        !matches!(
            error.kind(),
            NotFound | NotADirectory | PermissionDenied | UnexpectedEof | InvalidData
        )
    }
}

impl Web {
    /// Reads the folder at `path`. It, all it holds, and every folder on the way to it must belong to
    /// this process's user or to root, and be closed to the writes of others. No link is followed,
    /// on the way or inside.
    pub fn read(path: &Path, limits: &Limits) -> Result<Self, WebError> {
        let folder = Arc::new(open_folder(path)?);
        let mut finding = Finding {
            root: path,
            folder: folder.clone(),
            found: vec![],
            bytes: 0,
            limits,
        };
        finding.folder(&folder, path, "/", DEPTH)?;
        let holds = finding.bytes <= limits.web_held as u64;
        let mut read = HashMap::new();
        for placed in finding.found {
            let asked = placed.asked.clone();
            let (sum, bytes) = placed.read(path, holds || asked == INDEX)?;
            let body = bytes.map_or_else(|| Body::OnDisk(Arc::new(placed)), Body::Held);
            read.insert(asked, (sum, body));
        }
        let mut files = pair(read);
        let index = files.get_mut(INDEX);
        let index = index.ok_or_else(|| WebError::NoIndex(path.to_owned()))?;
        let Body::Held(page) = &index.plain.body else {
            unreachable!("the page is always held")
        };
        let needs = Needs {
            wasm: false,
            manifest: std::str::from_utf8(page).is_ok_and(|page| page.contains(MANIFEST)),
        };
        let page = told_where(page);
        index.nonce_at = nonce_at(&page);
        index.plain = Form {
            body: Body::Held(page),
            tag: None,
        };
        // What the service wrote is in none of them.
        index.coded.clear();
        let index = index.clone();
        let wasm = files.keys().any(|name| name.ends_with(".wasm"));
        Ok(Self {
            index,
            files,
            needs: Needs { wasm, ..needs },
        })
    }

    pub(crate) fn index(&self) -> &File {
        &self.index
    }

    pub(crate) fn file(&self, path: &str) -> Option<&File> {
        self.files.get(path)
    }

    pub(crate) fn needs(&self) -> Needs {
        self.needs
    }
}

/// Puts the compressed forms with the files they are of.
fn pair(mut read: HashMap<String, (String, Body)>) -> HashMap<String, File> {
    let mut coded = HashMap::new();
    for (asked, (sum, _)) in &read {
        for coding in Coding::ALL {
            let form = format!("{asked}.{}.{}", &sum[..16], coding.ending());
            if read.contains_key(&form) {
                coded.insert(form, (asked.clone(), coding));
            }
        }
    }
    let mut forms: HashMap<String, Vec<(Coding, Body)>> = HashMap::new();
    for (form, (asked, coding)) in coded {
        if let Some((_, body)) = read.remove(&form) {
            forms.entry(asked).or_default().push((coding, body));
        }
    }
    let file = |(asked, (sum, body)): (String, (String, Body))| {
        let mut coded = forms.remove(&asked).unwrap_or_default();
        coded.sort_by_key(|(coding, _)| *coding);
        let form = |body, more: &str| Form {
            body,
            tag: HeaderValue::from_str(&format!("\"{sum}{more}\"")).ok(),
        };
        let coded = coded.into_iter();
        let coded =
            coded.map(|(coding, body)| (coding, form(body, &format!("-{}", coding.name()))));
        let file = File {
            kind: kind(&asked),
            cache: cache(&asked),
            coded: coded.collect(),
            plain: form(body, ""),
            nonce_at: None,
        };
        (asked, file)
    };
    read.into_iter().map(file).collect()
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

/// Where the page has its place for a nonce: between the last two quotes of it.
fn nonce_at(page: &Bytes) -> Option<usize> {
    let at = std::str::from_utf8(page).ok()?.find(NO_NONCE)?;
    Some(at + NO_NONCE.rfind('"')?)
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

struct Finding<'a> {
    root: &'a Path,
    folder: Arc<OwnedFd>,
    found: Vec<Placed>,
    /// Bytes of all of them.
    bytes: u64,
    limits: &'a Limits,
}

impl Finding<'_> {
    /// Finds what `folder` holds. `asked` is what a request names it with, a slash at the end.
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
                FileType::RegularFile => self.file(&found, asked)?,
                _ => return Err(WebError::Unsafe(path, "is neither a file nor a folder")),
            }
        }
        Ok(())
    }

    fn file(&mut self, found: &Stat, asked: String) -> Result<(), WebError> {
        let Limits {
            web_files,
            web_bytes,
            ..
        } = *self.limits;
        if self.found.len() == web_files {
            return Err(WebError::TooMany(self.root.to_owned(), web_files));
        }
        let seen = Seen::of(found);
        self.bytes = self.bytes.saturating_add(seen.size);
        if self.bytes > web_bytes as u64 {
            return Err(WebError::TooLarge(self.root.to_owned(), web_bytes));
        }
        self.found.push(Placed {
            folder: self.folder.clone(),
            asked,
            seen,
        });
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
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// The `Cache-Control` of a file. One whose name carries the hash of its content never changes: the
/// build puts those in `assets`, as `<name>-<8 characters of base64url>.<ending>`. A name counts only
/// with a capital among the eight, as 98 in 100 hashes have, so that no word passes for one. One
/// taken for a plain name is only asked for again. Only a file of `assets` itself counts: Flutter puts its
/// own in folders of it, with no hash.
fn cache(asked: &str) -> &'static str {
    let hashed = asked
        .strip_prefix("/assets/")
        .filter(|name| !name.contains('/'))
        .and_then(|name| name.rsplit_once('.'))
        .and_then(|(stem, _)| stem.split_at_checked(stem.len().checked_sub(9)?))
        .and_then(|(_, end)| end.strip_prefix('-'))
        .is_some_and(|hash| hash.bytes().any(|b| b.is_ascii_uppercase()));
    if asked == INDEX {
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
        let Body::Held(page) = &read.index().plain.body else {
            panic!("the page is not held")
        };
        assert_eq!(&page[..], b"<html>");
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
    fn a_build_is_as_large_as_the_limits_and_not_one_more() {
        let (_dir, web) = build();
        let limits = Limits {
            web_files: 4,
            web_bytes: 100,
            ..Limits::default()
        };
        let refused = || Web::read(&web, &limits).err().expect("taken").to_string();
        write(&web.join("2.txt"), "");
        let rest = 100 - "<html>1".len();
        write(&web.join("3.txt"), vec![b'a'; rest]);
        assert_eq!(Web::read(&web, &limits).expect("4, of 100").files.len(), 4);
        write(&web.join("3.txt"), vec![b'a'; rest + 1]);
        assert!(refused().contains("more than 100 bytes"));
        write(&web.join("3.txt"), "");
        write(&web.join("one-more.txt"), "");
        assert!(refused().contains("more than 4 files"));
    }

    #[test]
    fn a_build_past_16_mib_is_on_the_disk_and_its_page_is_not() {
        let (_dir, web) = build();
        let held = |web: &Web| {
            let is_held = |file: &File| matches!(file.plain.body, Body::Held(_));
            let held = web.files.iter().filter(|(_, file)| is_held(file));
            let mut held: Vec<_> = held.map(|(name, _)| name.clone()).collect();
            held.sort_unstable();
            held
        };
        let rest = (16 << 20) - "<html>1".len();
        write(&web.join("2.txt"), vec![b'a'; rest]);
        assert_eq!(held(&read(&web).expect("16 MiB")).len(), 3);
        write(&web.join("2.txt"), vec![b'a'; rest + 1]);
        assert_eq!(held(&read(&web).expect("a byte more")), [INDEX]);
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
            // Flutter's, which carry no hash.
            ("/assets/assets/fonts/Figtree-SemiBold.ttf", "no-cache"),
            ("/assets/packages/icons/lib/Icons-Outlined.otf", "no-cache"),
            ("/licenses/OFL.txt", "no-cache"),
            ("/index.html", "no-store"),
        ] {
            assert_eq!(cache(name), cached, "{name}");
        }
    }
}
