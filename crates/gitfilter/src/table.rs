//! The daemon's record of the nodes the kernel holds, and of the handles it opened for them.
//!
//! A node's id comes from a counter and is never given out twice, so an id the kernel still holds
//! can only ever name the file it was handed out for. The file behind a node is its [`Key`]: the
//! backing folder, device and inode it lives at. A node records where the kernel reached it as
//! links, each a folder node and one name, so the path of anything below a folder follows that
//! folder when it moves, and a rename changes one link.

use std::collections::HashMap;
use std::os::fd::OwnedFd;

use rustix::io::Errno;

use crate::backing::Key;
use crate::limits::{DIR_HANDLES, FILE_HANDLES, LINKS_PER_NODE};
use crate::listing::Listing;
use crate::policy::{Name, ProjectPath, Side};

pub type NodeId = u64;

/// The project's root: the mount's root.
pub const ROOT: NodeId = 1;
/// The bot's git directory's root: the mount's `.git`.
pub const GIT_ROOT: NodeId = 2;

/// Folders deeper than this have no path the daemon will act on.
const MAX_DEPTH: usize = 4096;

/// One name a node was reached by.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Link {
    parent: NodeId,
    name: Name,
}

#[derive(Debug)]
pub struct Node {
    pub key: Key,
    pub dir: bool,
    /// Lookups in this folder ignore letter case, or may: a folder whose flags the daemon could
    /// not read when it first met it counts as one.
    pub folds: bool,
    /// A folder above it, by one of its links, ignores letter case.
    pub below_fold: bool,
    /// Where the kernel reached the node, as the daemon answered it. A folder has at most one.
    links: Vec<Link>,
    /// The paths the node had when its last link went, for changes through a handle that is
    /// still open.
    last: Vec<ProjectPath>,
    lookups: u64,
}

#[derive(Debug)]
pub struct Table {
    nodes: HashMap<NodeId, Node>,
    by_key: HashMap<Key, NodeId>,
    next: NodeId,
}

impl Table {
    pub fn new(project: Key, project_casefold: bool, git: Key) -> Table {
        let root = |key, folds| Node {
            key,
            dir: true,
            folds,
            below_fold: false,
            links: Vec::new(),
            last: Vec::new(),
            lookups: 1,
        };
        Table {
            nodes: HashMap::from([
                (ROOT, root(project, project_casefold)),
                (GIT_ROOT, root(git, false)),
            ]),
            by_key: HashMap::from([(project, ROOT), (git, GIT_ROOT)]),
            next: GIT_ROOT + 1,
        }
    }

    pub fn node(&self, id: NodeId) -> Result<&Node, Errno> {
        self.nodes.get(&id).ok_or(Errno::STALE)
    }

    pub fn side(&self, id: NodeId) -> Result<Side, Errno> {
        Ok(self.node(id)?.key.side)
    }

    /// The node the kernel holds for this file, if any.
    pub fn find(&self, key: Key) -> Option<NodeId> {
        self.by_key.get(&key).copied()
    }

    /// The path of a folder node.
    pub fn dir_path(&self, id: NodeId) -> Result<ProjectPath, Errno> {
        if !self.node(id)?.dir {
            return Err(Errno::NOTDIR);
        }
        let mut names = Vec::new();
        let mut at = id;
        while at != ROOT && at != GIT_ROOT {
            if names.len() >= MAX_DEPTH {
                return Err(Errno::NAMETOOLONG);
            }
            let node = self.node(at)?;
            let [link] = node.links.as_slice() else {
                return Err(Errno::NOENT);
            };
            names.push(link.name.clone());
            at = link.parent;
        }
        let mut path = ProjectPath::root();
        for name in names.iter().rev() {
            path = path.join(name);
        }
        Ok(path)
    }

    /// Every path the node is known by: its links, or where it last was. Fails when any link's
    /// path cannot be told, so a change is never judged against fewer paths than the node has.
    pub fn paths(&self, id: NodeId) -> Result<Vec<ProjectPath>, Errno> {
        if id == ROOT || id == GIT_ROOT {
            return Ok(vec![ProjectPath::root()]);
        }
        let node = self.node(id)?;
        if node.links.is_empty() {
            if node.last.is_empty() {
                return Err(Errno::NOENT);
            }
            return Ok(node.last.clone());
        }
        node.links
            .iter()
            .map(|link| Ok(self.dir_path(link.parent)?.join(&link.name)))
            .collect()
    }

    /// Whether the node still has a path the kernel reached it by.
    #[cfg(test)]
    pub fn linked(&self, id: NodeId) -> Result<bool, Errno> {
        Ok(id == ROOT || id == GIT_ROOT || !self.node(id)?.links.is_empty())
    }

    /// Whether names in this folder ignore letter case, or a folder above it does.
    pub fn folded(&self, id: NodeId) -> Result<bool, Errno> {
        let node = self.node(id)?;
        Ok(node.folds || node.below_fold)
    }

    /// What the daemon now knows of whether lookups in this folder ignore letter case, after its
    /// mode changed. `None` keeps what it knew.
    pub fn set_folds(&mut self, id: NodeId, folds: Option<bool>) {
        if let Some((node, folds)) = self.nodes.get_mut(&id).zip(folds) {
            node.folds = folds;
        }
    }

    /// Records a reply that hands the kernel the file `key` as `name` in `parent`: one more
    /// lookup. Returns the node's id. `folds` is whether lookups in it ignore letter case, `None`
    /// when that could not be read: a node met for the first time then counts as folding, and a
    /// known one keeps what it was.
    pub fn entered(
        &mut self,
        parent: NodeId,
        name: &Name,
        key: Key,
        dir: bool,
        folds: Option<bool>,
    ) -> Result<NodeId, Errno> {
        let link = Link {
            parent,
            name: name.clone(),
        };
        let below_fold = self.folded(parent)?;
        let id = match self.find(key) {
            Some(ROOT | GIT_ROOT) => return Err(Errno::IO),
            Some(id) => id,
            None => {
                let id = self.next;
                self.next = self.next.checked_add(1).ok_or(Errno::NFILE)?;
                self.nodes.insert(
                    id,
                    Node {
                        key,
                        dir,
                        folds: true,
                        below_fold,
                        links: Vec::new(),
                        last: Vec::new(),
                        lookups: 0,
                    },
                );
                self.by_key.insert(key, id);
                id
            }
        };
        let node = self.nodes.get_mut(&id).ok_or(Errno::STALE)?;
        node.dir = dir;
        if let Some(folds) = folds {
            node.folds = folds;
        }
        if dir {
            node.below_fold = below_fold;
            node.links = vec![link];
        } else if !node.links.contains(&link) {
            if node.links.len() >= LINKS_PER_NODE {
                return Err(Errno::MLINK);
            }
            node.below_fold |= below_fold;
            node.links.push(link);
        }
        node.lookups = node.lookups.saturating_add(1);
        Ok(id)
    }

    /// Whether one more link to this node may be recorded.
    pub fn link_room(&self, id: NodeId) -> Result<(), Errno> {
        if self.node(id)?.links.len() >= LINKS_PER_NODE {
            return Err(Errno::MLINK);
        }
        Ok(())
    }

    pub fn forget(&mut self, id: NodeId, count: u64) {
        if id == ROOT || id == GIT_ROOT {
            return;
        }
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        node.lookups = node.lookups.saturating_sub(count);
        if node.lookups == 0 {
            let key = node.key;
            self.nodes.remove(&id);
            if self.by_key.get(&key) == Some(&id) {
                self.by_key.remove(&key);
            }
        }
    }

    /// `name` in `parent` no longer leads to `id`. When that was the node's last link, it keeps
    /// the path as where it last was, and a new file at its inode gets a new node.
    pub fn unlinked(&mut self, id: NodeId, parent: NodeId, name: &Name) {
        let link = Link {
            parent,
            name: name.clone(),
        };
        let last = match self.nodes.get(&id) {
            Some(node) if node.links == [link.clone()] => self.paths(id).unwrap_or_default(),
            _ => Vec::new(),
        };
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        node.links.retain(|known| *known != link);
        if node.links.is_empty() {
            node.last = last;
            let key = node.key;
            if self.by_key.get(&key) == Some(&id) {
                self.by_key.remove(&key);
            }
        }
    }

    /// What a rename of `from` to `to` will do to the table, worked out before it happens, so a
    /// rename the table cannot record fails before it acts. `moved` names the nodes of what is at
    /// each end, when the kernel holds them.
    pub fn rename(
        &self,
        from: (NodeId, &Name),
        to: (NodeId, &Name),
        moved: Moved,
    ) -> Result<Renamed, Errno> {
        let a = Link {
            parent: from.0,
            name: from.1.clone(),
        };
        let b = Link {
            parent: to.0,
            name: to.1.clone(),
        };
        let mut plan = Renamed::default();
        let moves = match moved {
            Moved::Same => return Ok(plan),
            Moved::Exchange { source, target } => [(source, &a, &b), (target, &b, &a)],
            Moved::Replace { source, victim } => {
                plan.victim = victim.map(|victim| (victim, b.clone()));
                [(source, &a, &b), (None, &b, &a)]
            }
        };
        for (id, old, new) in moves {
            if let Some((id, node)) = id.and_then(|id| Some((id, self.nodes.get(&id)?))) {
                plan.relinks.push((id, relinked(node, old, new)?));
            }
        }
        Ok(plan)
    }

    /// Records a rename [`Table::rename`] worked out, once it happened.
    pub fn renamed(&mut self, plan: Renamed) {
        if let Some((victim, link)) = plan.victim {
            self.unlinked(victim, link.parent, &link.name);
        }
        for (id, links) in plan.relinks {
            if let Some(node) = self.nodes.get_mut(&id) {
                node.links = links;
            }
        }
    }
}

/// What a rename does to the table: [`Table::rename`].
#[derive(Debug, Default)]
pub struct Renamed {
    relinks: Vec<(NodeId, Vec<Link>)>,
    victim: Option<(NodeId, Link)>,
}

/// What a rename moves, for [`Table::rename`].
#[derive(Clone, Copy, Debug)]
pub enum Moved {
    /// Both names already led to one file, so the rename changed nothing.
    Same,
    Exchange {
        source: Option<NodeId>,
        target: Option<NodeId>,
    },
    Replace {
        source: Option<NodeId>,
        victim: Option<NodeId>,
    },
}

/// The links of `node` once the name `old` became `new`. A folder has one link whatever it was
/// known by; a file keeps its others, within [`LINKS_PER_NODE`].
fn relinked(node: &Node, old: &Link, new: &Link) -> Result<Vec<Link>, Errno> {
    if node.dir {
        return Ok(vec![new.clone()]);
    }
    let mut links: Vec<Link> = node
        .links
        .iter()
        .filter(|known| *known != old && *known != new)
        .cloned()
        .collect();
    if links.len() >= LINKS_PER_NODE {
        return Err(Errno::MLINK);
    }
    links.push(new.clone());
    Ok(links)
}

pub enum Handle {
    File {
        node: NodeId,
        fd: OwnedFd,
        writable: bool,
    },
    Dir(Listing),
}

/// The open handles, capped by [`FILE_HANDLES`] and [`DIR_HANDLES`].
#[derive(Default)]
pub struct Handles {
    open: HashMap<u64, Handle>,
    files: usize,
    dirs: usize,
    next: u64,
}

impl Handles {
    /// Fails with `ENFILE` when no more file handles may open.
    pub fn file_room(&self) -> Result<(), Errno> {
        if self.files >= FILE_HANDLES {
            return Err(Errno::NFILE);
        }
        Ok(())
    }

    /// Fails with `ENFILE` when no more folder handles may open.
    pub fn dir_room(&self) -> Result<(), Errno> {
        if self.dirs >= DIR_HANDLES {
            return Err(Errno::NFILE);
        }
        Ok(())
    }

    pub fn add(&mut self, handle: Handle) -> Result<u64, Errno> {
        match handle {
            Handle::File { .. } => self.file_room()?,
            Handle::Dir(_) => self.dir_room()?,
        }
        self.next = self.next.checked_add(1).ok_or(Errno::NFILE)?;
        match handle {
            Handle::File { .. } => self.files += 1,
            Handle::Dir(_) => self.dirs += 1,
        }
        self.open.insert(self.next, handle);
        Ok(self.next)
    }

    pub fn remove(&mut self, fh: u64) {
        match self.open.remove(&fh) {
            Some(Handle::File { .. }) => self.files -= 1,
            Some(Handle::Dir(_)) => self.dirs -= 1,
            None => {}
        }
    }

    /// The file handle `fh`, opened for `node` when given.
    pub fn file(&self, fh: u64, node: Option<NodeId>) -> Result<(&OwnedFd, bool), Errno> {
        match self.open.get(&fh) {
            Some(Handle::File {
                node: owner,
                fd,
                writable,
            }) if node.is_none_or(|node| node == *owner) => Ok((fd, *writable)),
            _ => Err(Errno::BADF),
        }
    }

    pub fn dir(&mut self, fh: u64) -> Result<&mut Listing, Errno> {
        match self.open.get_mut(&fh) {
            Some(Handle::Dir(listing)) => Ok(listing),
            _ => Err(Errno::BADF),
        }
    }

    /// An open file handle of `node`, a writable one first.
    pub fn of_node(&self, node: NodeId) -> Option<&OwnedFd> {
        let mut found = None;
        for handle in self.open.values() {
            if let Handle::File {
                node: owner,
                fd,
                writable,
            } = handle
                && *owner == node
            {
                if *writable {
                    return Some(fd);
                }
                found = Some(fd);
            }
        }
        found
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    fn key(ino: u64) -> Key {
        Key {
            side: Side::Project,
            dev: 1,
            ino,
        }
    }

    fn name(text: &str) -> Name {
        Name::new(OsStr::new(text)).unwrap()
    }

    fn path(text: &str) -> ProjectPath {
        ProjectPath::parse(OsStr::new(text)).unwrap()
    }

    fn table() -> Table {
        Table::new(
            key(100),
            false,
            Key {
                side: Side::BotGit,
                dev: 1,
                ino: 200,
            },
        )
    }

    fn mv(t: &mut Table, from: (NodeId, &Name), to: (NodeId, &Name), moved: Moved) {
        let plan = t.rename(from, to, moved).unwrap();
        t.renamed(plan);
    }

    fn paths(t: &Table, id: NodeId) -> Vec<ProjectPath> {
        let mut found = t.paths(id).unwrap();
        found.sort_by_key(|p| p.to_os_string());
        found
    }

    #[test]
    fn a_folder_rename_moves_everything_below_it() {
        let mut t = table();
        let a = t
            .entered(ROOT, &name("a"), key(3), true, Some(false))
            .unwrap();
        let b = t.entered(a, &name("b"), key(4), true, Some(false)).unwrap();
        let f = t
            .entered(b, &name("f"), key(5), false, Some(false))
            .unwrap();
        mv(
            &mut t,
            (ROOT, &name("a")),
            (ROOT, &name("z")),
            Moved::Replace {
                source: Some(a),
                victim: None,
            },
        );
        assert_eq!(paths(&t, f), [path("z/b/f")]);
        assert_eq!(t.dir_path(b).unwrap(), path("z/b"));
    }

    /// M3: the kernel never sends these, but the daemon must not corrupt its paths if one came.
    #[test]
    fn a_rename_between_names_of_one_file_changes_nothing() {
        let mut t = table();
        let f = t
            .entered(ROOT, &name("a"), key(3), false, Some(false))
            .unwrap();
        assert_eq!(
            t.entered(ROOT, &name("b"), key(3), false, Some(false))
                .unwrap(),
            f
        );
        for (from, to) in [("a", "a"), ("a", "b"), ("b", "a")] {
            mv(&mut t, (ROOT, &name(from)), (ROOT, &name(to)), Moved::Same);
            assert_eq!(paths(&t, f), [path("a"), path("b")]);
        }
    }

    #[test]
    fn an_exchange_swaps_two_names() {
        let mut t = table();
        let a = t
            .entered(ROOT, &name("a"), key(3), true, Some(false))
            .unwrap();
        let b = t
            .entered(ROOT, &name("b"), key(4), false, Some(false))
            .unwrap();
        let below = t
            .entered(a, &name("x"), key(5), false, Some(false))
            .unwrap();
        mv(
            &mut t,
            (ROOT, &name("a")),
            (ROOT, &name("b")),
            Moved::Exchange {
                source: Some(a),
                target: Some(b),
            },
        );
        assert_eq!(paths(&t, a), [path("b")]);
        assert_eq!(paths(&t, b), [path("a")]);
        assert_eq!(paths(&t, below), [path("b/x")]);
    }

    #[test]
    fn the_last_unlink_keeps_where_the_node_was_and_frees_its_inode() {
        let mut t = table();
        let d = t
            .entered(ROOT, &name("d"), key(3), true, Some(false))
            .unwrap();
        let f = t
            .entered(d, &name("f"), key(4), false, Some(false))
            .unwrap();
        t.entered(ROOT, &name("g"), key(4), false, Some(false))
            .unwrap();
        t.unlinked(f, d, &name("f"));
        assert_eq!(paths(&t, f), [path("g")]);
        assert_eq!(t.find(key(4)), Some(f));
        t.unlinked(f, ROOT, &name("g"));
        assert!(!t.linked(f).unwrap());
        assert_eq!(paths(&t, f), [path("g")]);
        assert_eq!(t.find(key(4)), None);
        let again = t
            .entered(ROOT, &name("g"), key(4), false, Some(false))
            .unwrap();
        assert_ne!(again, f, "an inode reused on disk gets a new node");
    }

    #[test]
    fn ids_are_never_given_out_twice() {
        let mut t = table();
        let a = t
            .entered(ROOT, &name("a"), key(3), false, Some(false))
            .unwrap();
        t.forget(a, 1);
        assert!(t.node(a).is_err());
        let b = t
            .entered(ROOT, &name("a"), key(3), false, Some(false))
            .unwrap();
        assert!(b > a);
        t.forget(ROOT, 10);
        assert!(t.node(ROOT).is_ok());
    }

    #[test]
    fn a_root_never_appears_as_a_child() {
        let mut t = table();
        assert_eq!(
            t.entered(ROOT, &name("loop"), key(100), true, Some(false)),
            Err(Errno::IO)
        );
    }

    #[test]
    fn links_per_node_are_capped() {
        let mut t = table();
        for i in 0..LINKS_PER_NODE {
            t.entered(ROOT, &name(&format!("l{i}")), key(3), false, Some(false))
                .unwrap();
        }
        let id = t.find(key(3)).unwrap();
        assert_eq!(t.link_room(id), Err(Errno::MLINK));
        assert_eq!(
            t.entered(ROOT, &name("over"), key(3), false, Some(false)),
            Err(Errno::MLINK)
        );
        assert_eq!(t.paths(id).unwrap().len(), LINKS_PER_NODE);
    }

    /// D2: a rename from a name the table did not record for a folder leaves it one link.
    #[test]
    fn a_folder_keeps_one_link_whatever_name_it_moved_from() {
        let mut t = table();
        let d = t
            .entered(ROOT, &name("d"), key(3), true, Some(false))
            .unwrap();
        let f = t
            .entered(d, &name("f"), key(4), false, Some(false))
            .unwrap();
        mv(
            &mut t,
            (ROOT, &name("D")),
            (ROOT, &name("e")),
            Moved::Replace {
                source: Some(d),
                victim: None,
            },
        );
        assert_eq!(t.dir_path(d).unwrap(), path("e"));
        assert_eq!(paths(&t, f), [path("e/f")]);
    }

    /// D2: a rename never records more links than the cap, even from a name the table did not
    /// record: it fails before it acts.
    #[test]
    fn a_rename_keeps_the_link_cap() {
        let mut t = table();
        for i in 0..LINKS_PER_NODE {
            t.entered(ROOT, &name(&format!("l{i}")), key(3), false, Some(false))
                .unwrap();
        }
        let id = t.find(key(3)).unwrap();
        let over = Moved::Replace {
            source: Some(id),
            victim: None,
        };
        assert_eq!(
            t.rename((ROOT, &name("unknown")), (ROOT, &name("over")), over)
                .err(),
            Some(Errno::MLINK)
        );
        mv(&mut t, (ROOT, &name("l0")), (ROOT, &name("m0")), over);
        assert_eq!(t.paths(id).unwrap().len(), LINKS_PER_NODE);
    }

    #[test]
    fn a_path_below_a_forgotten_folder_is_unknown() {
        let mut t = table();
        let d = t
            .entered(ROOT, &name("d"), key(3), true, Some(false))
            .unwrap();
        let f = t
            .entered(d, &name("f"), key(4), false, Some(false))
            .unwrap();
        t.forget(d, 1);
        assert!(t.paths(f).is_err(), "never judged against fewer paths");
    }

    #[test]
    fn handles_are_capped() {
        use rustix::process::{Resource, getrlimit, setrlimit};
        let mut limit = getrlimit(Resource::Nofile);
        limit.current = limit.maximum;
        setrlimit(Resource::Nofile, limit).unwrap();
        let mut h = Handles::default();
        let fd = || rustix::fs::open("/", rustix::fs::OFlags::PATH, rustix::fs::Mode::empty());
        let mut ids = Vec::new();
        for _ in 0..FILE_HANDLES {
            ids.push(
                h.add(Handle::File {
                    node: 3,
                    fd: fd().unwrap(),
                    writable: false,
                })
                .unwrap(),
            );
        }
        let over = h.add(Handle::File {
            node: 3,
            fd: fd().unwrap(),
            writable: false,
        });
        assert_eq!(over.err(), Some(Errno::NFILE));
        h.remove(ids[0]);
        h.remove(ids[0]);
        assert!(h.file_room().is_ok());
        assert_eq!(h.file(ids[1], Some(4)).err(), Some(Errno::BADF));
        assert!(h.file(ids[1], Some(3)).is_ok());
    }
}
