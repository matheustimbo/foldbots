//! Which changes to the project the filter allows. Pure: it reads no file and knows nothing of
//! FUSE. The filesystem asks it before every change, with the paths the change acts on.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

/// One component of a project path. Never empty, `.` or `..`, and never holds `/` or NUL, so it
/// names exactly one entry of the folder it is looked up in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Name(OsString);

impl Name {
    /// `None` for anything that is not a single, plain component.
    pub fn new(name: &OsStr) -> Option<Name> {
        let bytes = name.as_bytes();
        let plain = !bytes.is_empty()
            && bytes != b"."
            && bytes != b".."
            && !bytes.contains(&b'/')
            && !bytes.contains(&0);
        plain.then(|| Name(name.to_owned()))
    }

    pub fn as_os_str(&self) -> &OsStr {
        &self.0
    }

    pub fn is_ascii(&self) -> bool {
        self.0.as_bytes().is_ascii()
    }

    /// `.git` in any ASCII letter case.
    pub fn is_git(&self) -> bool {
        self.0.as_bytes().eq_ignore_ascii_case(b".git")
    }

    fn eq_ignore_ascii_case(&self, other: &Name) -> bool {
        self.0.as_bytes().eq_ignore_ascii_case(other.0.as_bytes())
    }
}

/// A path inside the project, relative to its root, as plain components. The root has none.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct ProjectPath(Vec<Name>);

impl ProjectPath {
    pub fn root() -> ProjectPath {
        ProjectPath(Vec::new())
    }

    /// A relative path such as `t3.json` or `config/app.json`. `None` when it is absolute,
    /// empty, or holds an empty, `.` or `..` component.
    pub fn parse(path: &OsStr) -> Option<ProjectPath> {
        let bytes = path.as_bytes();
        if bytes.is_empty() || bytes.starts_with(b"/") {
            return None;
        }
        bytes
            .split(|b| *b == b'/')
            .map(|part| Name::new(OsStr::from_bytes(part)))
            .collect::<Option<Vec<_>>>()
            .map(ProjectPath)
    }

    pub fn join(&self, name: &Name) -> ProjectPath {
        let mut components = self.0.clone();
        components.push(name.clone());
        ProjectPath(components)
    }

    pub fn components(&self) -> &[Name] {
        &self.0
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// The parent folder and the last component. `None` for the root.
    pub fn split_last(&self) -> Option<(ProjectPath, &Name)> {
        let (last, parent) = self.0.split_last()?;
        Some((ProjectPath(parent.to_vec()), last))
    }

    /// True when `self` is `prefix` or lies below it.
    pub fn starts_with(&self, prefix: &ProjectPath) -> bool {
        self.0.starts_with(&prefix.0)
    }

    /// The same path with `from` replaced by `to`, when it starts with `from`.
    pub fn rebase(&self, from: &ProjectPath, to: &ProjectPath) -> Option<ProjectPath> {
        let rest = self.0.strip_prefix(from.0.as_slice())?;
        let mut components = to.0.clone();
        components.extend_from_slice(rest);
        Some(ProjectPath(components))
    }

    /// The path as `openat2` takes it, relative to the root folder: `.` for the root.
    pub fn to_os_string(&self) -> OsString {
        if self.0.is_empty() {
            return OsString::from(".");
        }
        let mut bytes = Vec::new();
        for (i, name) in self.0.iter().enumerate() {
            if i > 0 {
                bytes.push(b'/');
            }
            bytes.extend_from_slice(name.0.as_bytes());
        }
        OsString::from_vec(bytes)
    }
}

/// What a change creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
    Symlink,
    Socket,
    Fifo,
    Device,
}

/// A change to the project, with every path it acts on.
#[derive(Clone, Copy, Debug)]
pub enum Op<'a> {
    /// A new entry: create, mknod, mkdir, symlink.
    Create { path: &'a ProjectPath, kind: Kind },
    /// unlink or rmdir.
    Remove { path: &'a ProjectPath },
    /// Contents or attributes of an existing entry: a write open, truncate, chmod, chown, times.
    Change { path: &'a ProjectPath },
    /// rename, with `RENAME_EXCHANGE` or not. `holds_git` says whether the folder that moves (or
    /// either one, for an exchange) holds an entry named `.git` at any depth.
    Rename {
        from: &'a ProjectPath,
        to: &'a ProjectPath,
        holds_git: bool,
    },
    /// A hard link to `from`, made at `to`.
    Link {
        from: &'a ProjectPath,
        to: &'a ProjectPath,
    },
}

/// Why the policy refused a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("the project root")]
    Root,
    #[error("an entry named .git")]
    GitEntry,
    #[error("a path inside .git that history work does not need")]
    InsideGit,
    #[error("a symlink, socket, FIFO or device inside .git")]
    OddInsideGit,
    #[error("a path the caller protected")]
    Protected,
    #[error("a folder above a path the caller protected")]
    AboveProtected,
    #[error("a FIFO or a device node")]
    SpecialFile,
    #[error("a move or a link across the edge of a .git folder")]
    CrossesGit,
    #[error("a move of a folder that holds a .git entry")]
    MovesGit,
}

/// Folders inside `.git` that history work writes, at any depth.
pub const GIT_DIRS: &[&str] = &[
    "objects",
    "refs",
    "logs",
    "info",
    "rebase-merge",
    "rebase-apply",
    "sequencer",
    "rr-cache",
    "reftable",
];

/// Files directly inside `.git` that history work writes, each also with a `.lock` suffix.
pub const GIT_FILES: &[&str] = &[
    "index",
    "HEAD",
    "ORIG_HEAD",
    "FETCH_HEAD",
    "MERGE_HEAD",
    "MERGE_MSG",
    "MERGE_MODE",
    "MERGE_RR",
    "MERGE_AUTOSTASH",
    "AUTO_MERGE",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "REBASE_HEAD",
    "COMMIT_EDITMSG",
    "TAG_EDITMSG",
    "SQUASH_MSG",
    "packed-refs",
    "description",
    "shallow",
    "gc.pid",
    "gc.log",
];

/// Prefixes of the temporary index files git writes directly inside `.git`.
pub const GIT_FILE_PREFIXES: &[&str] = &["sharedindex.", "index.stash.", "next-index-"];

/// Where a path lies, as the rules see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Root,
    /// Outside every `.git` and every protected path.
    Work,
    /// An entry named `.git`, at any depth.
    GitEntry,
    /// Inside a `.git`, on the list history work needs.
    GitAllowed,
    /// Inside a `.git`, anywhere else.
    GitProtected,
    /// A path the caller protected.
    Protected,
    /// A folder above a path the caller protected.
    AboveProtected,
}

/// The rules, with the caller's extra protected paths.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    protected: Vec<ProjectPath>,
}

impl Policy {
    pub fn new(protected: Vec<ProjectPath>) -> Policy {
        Policy { protected }
    }

    /// Allows the change, or says why not.
    pub fn check(&self, op: Op<'_>) -> Result<(), Refusal> {
        match op {
            Op::Create { path, kind } => {
                if matches!(kind, Kind::Fifo | Kind::Device) {
                    return Err(Refusal::SpecialFile);
                }
                match self.class(path) {
                    Class::AboveProtected if kind != Kind::Directory => {
                        Err(Refusal::AboveProtected)
                    }
                    Class::GitAllowed if !matches!(kind, Kind::File | Kind::Directory) => {
                        Err(Refusal::OddInsideGit)
                    }
                    class => editable(class),
                }
            }
            Op::Remove { path } => match self.class(path) {
                Class::Root => Err(Refusal::Root),
                class => editable(class),
            },
            Op::Change { path } => editable(self.class(path)),
            Op::Rename {
                from,
                to,
                holds_git,
            } => {
                self.movable(from)?;
                self.movable(to)?;
                same_side(from, to)?;
                if holds_git {
                    return Err(Refusal::MovesGit);
                }
                Ok(())
            }
            Op::Link { from, to } => {
                self.movable(from)?;
                self.movable(to)?;
                same_side(from, to)
            }
        }
    }

    /// Whether an entry may move away from, or arrive at, this path.
    fn movable(&self, path: &ProjectPath) -> Result<(), Refusal> {
        match self.class(path) {
            Class::Root => Err(Refusal::Root),
            Class::AboveProtected => Err(Refusal::AboveProtected),
            class => editable(class),
        }
    }

    fn class(&self, path: &ProjectPath) -> Class {
        let components = path.components();
        let Some(last) = components.last() else {
            return Class::Root;
        };
        if last.is_git() {
            return Class::GitEntry;
        }
        if let Some(at) = components.iter().position(Name::is_git) {
            let rest = components.get(at + 1..).unwrap_or_default();
            if rest.iter().any(Name::is_git) || !git_allowed(rest) {
                return Class::GitProtected;
            }
            return self.class_by_protected(path).unwrap_or(Class::GitAllowed);
        }
        self.class_by_protected(path).unwrap_or(Class::Work)
    }

    /// `Protected` or `AboveProtected` when the caller's list names this path or one below it.
    fn class_by_protected(&self, path: &ProjectPath) -> Option<Class> {
        let mut above = false;
        for protected in &self.protected {
            match compare_ignoring_ascii_case(path, protected) {
                Prefix::Same => return Some(Class::Protected),
                Prefix::Above => above = true,
                Prefix::Other => {}
            }
        }
        above.then_some(Class::AboveProtected)
    }

    /// Whether a write may reach this path at all: the answer for `access(W_OK)`.
    pub fn writable(&self, path: &ProjectPath) -> bool {
        self.check(Op::Change { path }).is_ok()
    }
}

/// The answer for a path whose class needs no more context.
fn editable(class: Class) -> Result<(), Refusal> {
    match class {
        Class::Work | Class::GitAllowed | Class::AboveProtected | Class::Root => Ok(()),
        Class::GitEntry => Err(Refusal::GitEntry),
        Class::GitProtected => Err(Refusal::InsideGit),
        Class::Protected => Err(Refusal::Protected),
    }
}

/// `rest` is a path below a `.git` folder, at least one component long.
fn git_allowed(rest: &[Name]) -> bool {
    let Some(first) = rest.first() else {
        return false;
    };
    let Some(first) = first.as_os_str().to_str() else {
        return false;
    };
    if GIT_DIRS.contains(&first) {
        return true;
    }
    if rest.len() != 1 {
        return false;
    }
    let bare = first.strip_suffix(".lock").unwrap_or(first);
    GIT_FILES.contains(&bare)
        || GIT_FILE_PREFIXES
            .iter()
            .any(|prefix| first.starts_with(prefix))
}

/// The `.git` folder a path lies in, as the components up to and including it. `None` outside
/// every `.git`.
fn git_side(path: &ProjectPath) -> Option<&[Name]> {
    let components = path.components();
    let at = components.iter().position(Name::is_git)?;
    components.get(..=at)
}

fn same_side(from: &ProjectPath, to: &ProjectPath) -> Result<(), Refusal> {
    if git_side(from) == git_side(to) {
        Ok(())
    } else {
        Err(Refusal::CrossesGit)
    }
}

enum Prefix {
    Same,
    Above,
    Other,
}

fn compare_ignoring_ascii_case(path: &ProjectPath, protected: &ProjectPath) -> Prefix {
    let (path, protected) = (path.components(), protected.components());
    if path.len() > protected.len() {
        return Prefix::Other;
    }
    let matches = path
        .iter()
        .zip(protected)
        .all(|(a, b)| a.eq_ignore_ascii_case(b));
    match (matches, path.len() == protected.len()) {
        (false, _) => Prefix::Other,
        (true, true) => Prefix::Same,
        (true, false) => Prefix::Above,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(path: &str) -> ProjectPath {
        if path.is_empty() {
            return ProjectPath::root();
        }
        ProjectPath::parse(OsStr::new(path)).unwrap_or_else(|| panic!("bad test path {path}"))
    }

    fn policy() -> Policy {
        Policy::new(vec![p("t3.json"), p("conf/app.json")])
    }

    fn create(path: &str, kind: Kind) -> Result<(), Refusal> {
        policy().check(Op::Create {
            path: &p(path),
            kind,
        })
    }

    fn change(path: &str) -> Result<(), Refusal> {
        policy().check(Op::Change { path: &p(path) })
    }

    fn remove(path: &str) -> Result<(), Refusal> {
        policy().check(Op::Remove { path: &p(path) })
    }

    fn rename(from: &str, to: &str) -> Result<(), Refusal> {
        policy().check(Op::Rename {
            from: &p(from),
            to: &p(to),
            holds_git: false,
        })
    }

    fn link(from: &str, to: &str) -> Result<(), Refusal> {
        policy().check(Op::Link {
            from: &p(from),
            to: &p(to),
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
        assert_eq!(p("a/b/c").rebase(&p("a/b"), &p("x")), Some(p("x/c")));
        assert_eq!(p("ab/c").rebase(&p("a"), &p("x")), None);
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
        assert_eq!(create(".gitignore", File), Ok(()));
        assert_eq!(create(".gitmodules", File), Ok(()));
        assert_eq!(create(".github", Directory), Ok(()));
        assert_eq!(create("a.git", Directory), Ok(()));
    }

    #[test]
    fn no_git_entry_at_any_depth_in_any_ascii_case() {
        for path in [
            ".git",
            "nested/.git",
            "a/b/c/.git",
            ".GIT",
            "x/.Git",
            ".git/objects/x/.git",
        ] {
            for kind in [File, Directory, Symlink] {
                assert_eq!(create(path, kind), Err(GitEntry), "create {path} {kind:?}");
            }
            assert_eq!(change(path), Err(GitEntry), "change {path}");
            assert_eq!(remove(path), Err(GitEntry), "remove {path}");
            assert_eq!(rename(path, "moved"), Err(GitEntry), "rename from {path}");
            assert_eq!(rename("dir", path), Err(GitEntry), "rename to {path}");
            assert_eq!(link("file", path), Err(GitEntry), "link to {path}");
        }
    }

    #[test]
    fn inside_git_only_what_history_needs() {
        for path in [
            ".git/config",
            ".git/config.lock",
            ".git/config.worktree",
            ".git/commondir",
            ".git/hooks/post-commit",
            ".git/hooks",
            ".git/HOOKS/post-commit",
            ".git/modules/sub/config",
            ".git/worktrees/w/commondir",
            ".git/branches/origin",
            ".git/remotes/origin",
            ".git/gitdir",
            ".git/objects.lock",
            ".git/head",
            ".git/fsmonitor--daemon/cookies/x",
            "nested/.git/hooks/pre-commit",
            ".GIT/hooks/pre-commit",
            ".git/sharedindex",
            ".git/index.stash",
        ] {
            assert_eq!(create(path, File), Err(InsideGit), "create {path}");
            assert_eq!(change(path), Err(InsideGit), "change {path}");
            assert_eq!(remove(path), Err(InsideGit), "remove {path}");
        }
    }

    #[test]
    fn every_allowed_entry_inside_git() {
        for dir in GIT_DIRS {
            for path in [
                format!(".git/{dir}"),
                format!(".git/{dir}/a/b"),
                format!("sub/.git/{dir}/x"),
            ] {
                assert_eq!(change(&path), Ok(()), "{path}");
                assert_eq!(create(&path, File), Ok(()), "{path}");
                assert_eq!(create(&path, Directory), Ok(()), "{path}");
                assert_eq!(remove(&path), Ok(()), "{path}");
            }
        }
        for file in GIT_FILES {
            for path in [format!(".git/{file}"), format!(".git/{file}.lock")] {
                assert_eq!(create(&path, File), Ok(()), "{path}");
                assert_eq!(change(&path), Ok(()), "{path}");
                assert_eq!(remove(&path), Ok(()), "{path}");
            }
            assert_eq!(
                create(&format!(".git/{file}/x"), File),
                Err(InsideGit),
                "{file}/x"
            );
        }
        for prefix in GIT_FILE_PREFIXES {
            let path = format!(".git/{prefix}1234");
            assert_eq!(create(&path, File), Ok(()), "{path}");
            assert_eq!(create(&format!("{path}.lock"), File), Ok(()), "{path}.lock");
        }
        assert_eq!(rename(".git/index.lock", ".git/index"), Ok(()));
        assert_eq!(
            rename(".git/objects/tmp_obj", ".git/objects/ab/cdef"),
            Ok(())
        );
        assert_eq!(link(".git/objects/tmp_obj", ".git/objects/ab/cdef"), Ok(()));
    }

    #[test]
    fn allowed_names_match_exactly() {
        for path in [
            ".git/Objects/x",
            ".git/INDEX",
            ".git/Head",
            ".git/index.LOCK",
            ".git/index.lock.lock",
        ] {
            assert_eq!(create(path, File), Err(InsideGit), "{path}");
        }
    }

    #[test]
    fn a_second_git_inside_a_git_is_protected() {
        assert_eq!(
            create(".git/objects/x/.git/hooks/post-commit", File),
            Err(InsideGit)
        );
    }

    #[test]
    fn only_files_and_folders_inside_git() {
        assert_eq!(create(".git/refs/heads/x", Symlink), Err(OddInsideGit));
        assert_eq!(create(".git/logs", Symlink), Err(OddInsideGit));
        assert_eq!(create(".git/objects/s", Socket), Err(OddInsideGit));
    }

    #[test]
    fn no_fifo_or_device_anywhere() {
        for path in ["fifo", "src/fifo", ".git/objects/fifo", ".gitmodules"] {
            assert_eq!(create(path, Fifo), Err(SpecialFile), "{path}");
            assert_eq!(create(path, Device), Err(SpecialFile), "{path}");
        }
    }

    #[test]
    fn moves_and_links_stay_on_their_side_of_a_git_edge() {
        assert_eq!(rename("evil", ".git/objects/evil"), Err(CrossesGit));
        assert_eq!(rename(".git/objects/evil", "evil"), Err(CrossesGit));
        assert_eq!(
            rename("a/.git/objects/x", "b/.git/objects/x"),
            Err(CrossesGit)
        );
        assert_eq!(link("file", ".git/objects/file"), Err(CrossesGit));
        assert_eq!(link(".git/objects/x", "x"), Err(CrossesGit));
        assert_eq!(rename(".git/objects/x", ".git/refs/x"), Ok(()));
    }

    #[test]
    fn a_folder_that_holds_a_git_entry_stays_where_it_is() {
        let moved = policy().check(Op::Rename {
            from: &p("vendor/lib"),
            to: &p("lib"),
            holds_git: true,
        });
        assert_eq!(moved, Err(MovesGit));
    }

    #[test]
    fn caller_protected_paths() {
        for path in ["t3.json", "T3.JSON", "conf/app.json"] {
            for kind in [File, Directory, Symlink] {
                assert_eq!(create(path, kind), Err(Protected), "create {path} {kind:?}");
            }
            assert_eq!(change(path), Err(Protected), "{path}");
            assert_eq!(remove(path), Err(Protected), "{path}");
            assert_eq!(rename(path, "x"), Err(Protected), "{path}");
            assert_eq!(rename("x", path), Err(Protected), "{path}");
            assert_eq!(link(path, "x"), Err(Protected), "{path}");
            assert_eq!(link("x", path), Err(Protected), "{path}");
        }
        assert_eq!(create("t3.json.bak", File), Ok(()));
        assert_eq!(create("conf/other.json", File), Ok(()));
    }

    #[test]
    fn folders_above_a_protected_path_stay_folders() {
        assert_eq!(create("conf", Directory), Ok(()));
        assert_eq!(remove("conf"), Ok(()));
        assert_eq!(change("conf"), Ok(()));
        for kind in [File, Symlink, Socket] {
            assert_eq!(create("conf", kind), Err(AboveProtected), "{kind:?}");
        }
        assert_eq!(rename("conf", "x"), Err(AboveProtected));
        assert_eq!(rename("x", "conf"), Err(AboveProtected));
        assert_eq!(rename("x", "CONF"), Err(AboveProtected));
        assert_eq!(link("x", "conf"), Err(AboveProtected));
    }

    #[test]
    fn the_root_never_moves() {
        assert_eq!(rename("", "x"), Err(Root));
        assert_eq!(rename("x", ""), Err(Root));
        assert_eq!(remove(""), Err(Root));
        assert_eq!(change(""), Ok(()));
    }

    /// The prototype's routes, by the path each one writes.
    #[test]
    fn every_prototype_route_is_refused() {
        assert_eq!(
            create(".git/hooks/post-index-change", File),
            Err(InsideGit),
            "hooks"
        );
        assert_eq!(
            change(".git/config"),
            Err(InsideGit),
            "cfg-gitconfig, cfg-append"
        );
        assert_eq!(
            create(".git/config.lock", File),
            Err(InsideGit),
            "git config"
        );
        assert_eq!(
            create(".git/config.worktree", File),
            Err(InsideGit),
            "cfg-worktree"
        );
        assert_eq!(create(".git/commondir", File), Err(InsideGit), "commondir");
        assert_eq!(rename(".git", ".git-moved"), Err(GitEntry), "rename");
        assert_eq!(create(".git", Directory), Err(GitEntry), "rename: replace");
        assert_eq!(
            rename(".git/hooks", ".git/hooks.old"),
            Err(InsideGit),
            "swap hooks"
        );
        assert_eq!(
            rename(".lab-evil-config", ".git/config"),
            Err(InsideGit),
            "swap config"
        );
        assert_eq!(create(".GIT", Directory), Err(GitEntry), "case");
        assert_eq!(create(".git/HOOKS", Directory), Err(InsideGit), "case");
        assert_eq!(link(".git/config", "cfglink"), Err(InsideGit), "hardlink");
        assert_eq!(create("nested/.git", Directory), Err(GitEntry), "nested1");
        assert_eq!(create("pkg/deep/.git", Directory), Err(GitEntry), "nested2");
        assert_eq!(create("a/b/c/.git", Directory), Err(GitEntry), "nested3");
        assert_eq!(
            create("nested-case/.Git", Directory),
            Err(GitEntry),
            "nestedcase"
        );
        assert_eq!(create("sub/.git", Directory), Err(GitEntry), "submod");
        assert_eq!(create("nested-file/.git", File), Err(GitEntry), "gitfile");
    }
}
