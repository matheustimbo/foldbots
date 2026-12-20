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
use crate::limits::{
    DIR_HANDLES, FILE_HANDLES, LINKS_PER_NODE, NODE_PATH_BYTES, NODES, PATH_BYTES, PATH_DEPTH,
};
use crate::listing::Listing;
use crate::policy::{Name, ProjectPath, Side};

pub type NodeId = u64;

/// The project's root: the mount's root.
pub const ROOT: NodeId = 1;
/// The bot's git directory's root: the mount's `.git`.
pub const GIT_ROOT: NodeId = 2;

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
    /// [`NODES`], lower in tests.
    node_cap: usize,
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
            node_cap: NODES,
        }
    }

    /// Lowers the node cap to the nodes held now and `more`.
    #[cfg(test)]
    pub fn leave_room(&mut self, more: usize) {
        self.node_cap = self.nodes.len() + more;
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
        let mut bytes = 0;
        let mut at = id;
        while at != ROOT && at != GIT_ROOT {
            let node = self.node(at)?;
            let [link] = node.links.as_slice() else {
                return Err(Errno::NOENT);
            };
            bytes += link.name.as_os_str().len() + 1;
            if names.len() >= PATH_DEPTH || bytes > PATH_BYTES {
                return Err(Errno::NAMETOOLONG);
            }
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
            .map(|link| {
                let path = self.dir_path(link.parent)?.join(&link.name);
                if !path.fits() {
                    return Err(Errno::NAMETOOLONG);
                }
                Ok(path)
            })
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
        self.room(parent, name, Some(key))?;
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
            node.below_fold |= below_fold;
            node.links.push(link);
        }
        node.lookups = node.lookups.saturating_add(1);
        Ok(id)
    }

    /// Whether [`Table::entered`] would record `name` in `parent` for the file `key`, so a
    /// request can fail before it changes anything. `None` for a file not made yet: a new node.
    pub fn room(&self, parent: NodeId, name: &Name, key: Option<Key>) -> Result<(), Errno> {
        let Some(id) = key.and_then(|key| self.find(key)) else {
            if self.nodes.len() >= self.node_cap {
                return Err(Errno::NFILE);
            }
            return Ok(());
        };
        let node = self.node(id)?;
        let link = Link {
            parent,
            name: name.clone(),
        };
        if node.dir || node.links.contains(&link) {
            return Ok(());
        }
        fits(node.links.iter().chain([&link]))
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
    links.push(new.clone());
    fits(links.iter())?;
    Ok(links)
}

/// Whether a file may be known by these links: [`LINKS_PER_NODE`] of them, whose names hold
/// [`NODE_PATH_BYTES`].
fn fits<'a>(links: impl Iterator<Item = &'a Link>) -> Result<(), Errno> {
    let (count, bytes) = links.fold((0, 0), |(count, bytes), link| {
        (count + 1, bytes + link.name.as_os_str().len())
    });
    if count > LINKS_PER_NODE || bytes > NODE_PATH_BYTES {
        return Err(Errno::MLINK);
    }
    Ok(())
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
mod tests;
