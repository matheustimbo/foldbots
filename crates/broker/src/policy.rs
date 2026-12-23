//! The node's policy file: per bot, which projects it may reach, what it may do there, and how
//! many threads it may launch.
//!
//! ```json
//! {
//!   "format": 1,
//!   "revision": 7,
//!   "bots": {
//!     "green": {
//!       "launch_budget": 2,
//!       "projects": { "p-green": ["read", "launch"], "p-common": ["read"] }
//!     }
//!   }
//! }
//! ```
//!
//! A project whose access list is empty reads as if it were not named: the bot does not reach it.
//!
//! A bot may also have a `git` rule, which says which of its imports and publishes go through
//! without the owner's grant (see [`GitMode`]):
//!
//! ```json
//! "git": { "mode": "own_branches", "prefix": "foldbots/green/", "remotes": ["origin"] }
//! ```
//!
//! `mode` is `approve` (the default when `git` is absent), `approve_push` or `own_branches`;
//! `prefix` (default `foldbots/<bot>/`) and `remotes` (default none) are read only with
//! `own_branches`, and given with another mode make the file invalid. The field came within
//! format 1: a file without it reads as before, but a broker older than the field refuses a file
//! that has it, as it refuses any unknown field.
//!
//! With `approve_push` and `own_branches`, imports that go through without a grant have a budget,
//! past which they wait for the owner like any import under `approve`:
//!
//! - `max_refs` (default [`DEFAULT_MAX_REFS`]): the most refs the bot may have in its namespace of
//!   the owner's repository. An import that would add one more waits; one that moves an existing
//!   ref does not.
//! - `free_import_bytes_per_day` (default [`DEFAULT_FREE_IMPORT_BYTES_PER_DAY`]): the bytes the
//!   owner's repository may receive from the bot's free imports in the last 24 hours, counted in
//!   hourly steps. Bytes count when the port moves them into the owner's store, whatever the
//!   import does next and whether or not the bot still waits for it. Once spent, the next free
//!   import waits. The import that crosses the budget still goes through, so the bytes received
//!   can pass it by one import's bound. The count lives in the broker's memory: a restart of the
//!   broker starts every bot's 24 hours empty.
//!
//! Imports that run at the same time each see the namespace as it was before them, so up to
//! [`crate::MAX_ENGINE_CALLS_PER_BOT`] refs can be added past `max_refs`.
//!
//! A bot's name is 1 to [`crate::git::MAX_BOT_NAME`] ASCII letters, digits, `-` and `_`, the first
//! a letter or a digit: it names the bot's git namespace. A policy naming any other bot is
//! invalid, and so is one naming two bots whose names differ only in letter case (`green` and
//! `Green`), which a filesystem that ignores case reads as one namespace.
//!
//! An owner's grant lives as long as its bot reaches its project: a reload that keeps the bot's
//! reach keeps the grant, also when it changes the bot's git rule.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;

use node::BotId;
use rustix::fs::OFlags;
use rustix::io::Errno;
use serde::Deserialize;

use crate::engine::ProjectId;

mod git_rule;
use git_rule::GitFile;
pub use git_rule::{DEFAULT_FREE_IMPORT_BYTES_PER_DAY, DEFAULT_MAX_REFS, GitMode};
pub(crate) use git_rule::{GitRule, Seen};

/// The one file format this broker reads.
pub const POLICY_FORMAT: u64 = 1;
/// A policy file over this many bytes is not read.
pub const MAX_POLICY_FILE: u64 = 1024 * 1024;

/// What a bot may do in one project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// List the project's threads and read them.
    Read,
    /// Start threads in the project, within the bot's launch budget.
    Launch,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u64,
    revision: u64,
    bots: BTreeMap<String, BotFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BotFile {
    launch_budget: u32,
    projects: BTreeMap<ProjectId, BTreeSet<Access>>,
    #[serde(default)]
    git: Option<GitFile>,
}

/// A parsed policy. Only [`Policy::parse`] makes one, so a policy in hand is a valid one.
#[derive(Clone, Debug)]
pub struct Policy {
    revision: u64,
    /// The file's bytes, at most [`MAX_POLICY_FILE`], so a changed file that kept its revision is
    /// told apart exactly, with no hash whose algorithm could change.
    bytes: Arc<[u8]>,
    bots: HashMap<BotId, BotPolicy>,
}

#[derive(Clone, Debug)]
pub(crate) struct BotPolicy {
    pub(crate) launch_budget: u32,
    pub(crate) projects: BTreeMap<ProjectId, BTreeSet<Access>>,
    pub(crate) git: GitRule,
}

#[derive(Debug, thiserror::Error)]
pub enum PolicyError {
    #[error("cannot read the policy file: {0}")]
    Read(std::io::ErrorKind),
    #[error("the policy file is not a regular file")]
    NotAFile,
    #[error("the policy file is over {MAX_POLICY_FILE} bytes")]
    TooLarge,
    #[error("the policy file is not valid: {0}")]
    Invalid(String),
    /// The caller's own reader refused the file or what it says.
    #[error("the policy file is refused: {0}")]
    Refused(String),
    #[error("the policy file has format {0}, and this broker reads only format {POLICY_FORMAT}")]
    Format(u64),
    #[error("the policy file has revision {offered}, older than revision {seen} already loaded")]
    Rollback { offered: u64, seen: u64 },
    #[error("the policy file changed and kept revision {revision}: a change needs a new revision")]
    SameRevision { revision: u64 },
}

impl Policy {
    pub fn parse(bytes: &[u8]) -> Result<Self, PolicyError> {
        let file: File =
            serde_json::from_slice(bytes).map_err(|e| PolicyError::Invalid(e.to_string()))?;
        if file.format != POLICY_FORMAT {
            return Err(PolicyError::Format(file.format));
        }
        let mut bots = HashMap::new();
        for (name, bot) in file.bots {
            if !crate::git::plain_bot_name(&name) {
                return Err(PolicyError::Invalid(format!(
                    "bot {name:?}: a bot's name is 1 to {} ASCII letters, digits, '-' and '_', \
                     the first a letter or a digit",
                    crate::git::MAX_BOT_NAME
                )));
            }
            // A project with an empty access list reads as no entry, so emptying a list revokes
            // the project like removing it does.
            let projects = bot
                .projects
                .into_iter()
                .filter(|(_, granted)| !granted.is_empty())
                .collect();
            if let Some(other) = bots
                .keys()
                .find(|other: &&BotId| other.as_str().eq_ignore_ascii_case(&name))
            {
                return Err(PolicyError::Invalid(format!(
                    "bots {:?} and {name:?}: two bots' names may not differ only in letter \
                     case, which a filesystem that ignores case reads as one namespace",
                    other.as_str()
                )));
            }
            let git = GitRule::parse(&name, bot.git)?;
            bots.insert(
                BotId::new(name),
                BotPolicy {
                    launch_budget: bot.launch_budget,
                    projects,
                    git,
                },
            );
        }
        Ok(Self {
            revision: file.revision,
            bytes: bytes.into(),
            bots,
        })
    }

    /// Reads and parses the file at `path`: a regular file, not a symlink, of at most
    /// [`MAX_POLICY_FILE`] bytes.
    pub fn read(path: &Path) -> Result<Self, PolicyError> {
        // `O_NOFOLLOW` refuses a symlink at the path. `O_NONBLOCK` keeps a FIFO from blocking the
        // open and `O_NOCTTY` a terminal from becoming this process's; neither changes how a
        // regular file reads. The checks below read the open file, so the file checked is the
        // file read.
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(flags.bits() as i32)
            .open(path)
            .map_err(|e| match Errno::from_io_error(&e) {
                Some(Errno::LOOP) => PolicyError::NotAFile,
                _ => PolicyError::Read(e.kind()),
            })?;
        Self::read_open(file)
    }

    /// Reads and parses `file`, open already: a regular file of at most [`MAX_POLICY_FILE`]
    /// bytes. A caller that judges the file by its descriptor first hands over that descriptor,
    /// so the file judged is the file read.
    pub fn read_open(file: std::fs::File) -> Result<Self, PolicyError> {
        let meta = file.metadata().map_err(|e| PolicyError::Read(e.kind()))?;
        if !meta.is_file() {
            return Err(PolicyError::NotAFile);
        }
        let mut bytes = Vec::new();
        file.take(MAX_POLICY_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| PolicyError::Read(e.kind()))?;
        if bytes.len() as u64 > MAX_POLICY_FILE {
            return Err(PolicyError::TooLarge);
        }
        Self::parse(&bytes)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// This policy as `revision`, with `bots` besides its own: each launches nothing, reaches no
    /// project and has the git mode given with it. Whatever this policy says of one of their
    /// names, in any letter case, is left out.
    pub fn joined(&self, revision: u64, bots: &[(BotId, GitMode)]) -> Result<Self, PolicyError> {
        let mut joined = Self {
            revision,
            ..self.clone()
        };
        for (id, mode) in bots {
            let name = id.as_str();
            if !crate::git::plain_bot_name(name) {
                return Err(PolicyError::Invalid(format!("bot {name:?} is not a name")));
            }
            joined
                .bots
                .retain(|held, _| !held.as_str().eq_ignore_ascii_case(name));
            let policy = BotPolicy {
                launch_budget: 0,
                projects: BTreeMap::new(),
                git: GitRule::of(name, *mode)?,
            };
            joined.bots.insert(id.clone(), policy);
        }
        Ok(joined)
    }

    pub(crate) fn bot(&self, bot: &BotId) -> Option<&BotPolicy> {
        self.bots.get(bot)
    }

    /// The bots some of whose publishes go through without the owner's grant
    /// ([`GitMode::OwnBranches`]), in the order of their names.
    pub fn publishing_alone(&self) -> Vec<&BotId> {
        let mut bots: Vec<&BotId> = self
            .bots
            .iter()
            .filter(|(_, bot)| matches!(bot.git, GitRule::OwnBranches { .. }))
            .map(|(id, _)| id)
            .collect();
        bots.sort_unstable_by_key(|id| id.as_str());
        bots
    }

    /// Whether both bots have some access, of whatever kind, to one same project.
    pub fn share_a_project(&self, a: &BotId, b: &BotId) -> bool {
        self.bot(a)
            .is_some_and(|a| a.projects.keys().any(|project| self.reaches(b, project)))
    }

    /// Whether `bot` has any access to `project`. An authorization lives only as long as this
    /// holds.
    pub(crate) fn reaches(&self, bot: &BotId, project: &ProjectId) -> bool {
        self.bot(bot)
            .is_some_and(|p| p.projects.contains_key(project))
    }
}

/// The revisions one policy file went through: a change needs a higher one.
#[derive(Clone, Debug, Default)]
pub struct Revisions(Option<(u64, Arc<[u8]>)>);

impl Revisions {
    /// Takes `policy` as the newest, or refuses one older than the newest taken, or changed with
    /// the same revision.
    pub fn take(&mut self, policy: &Policy) -> Result<(), PolicyError> {
        match &self.0 {
            Some((seen, _)) if policy.revision < *seen => Err(PolicyError::Rollback {
                offered: policy.revision,
                seen: *seen,
            }),
            Some((seen, bytes)) if policy.revision == *seen && policy.bytes != *bytes => {
                Err(PolicyError::SameRevision { revision: *seen })
            }
            _ => {
                self.0 = Some((policy.revision, policy.bytes.clone()));
                Ok(())
            }
        }
    }
}

impl BotPolicy {
    pub(crate) fn may(&self, project: &ProjectId, access: Access) -> bool {
        self.projects
            .get(project)
            .is_some_and(|granted| granted.contains(&access))
    }

    pub(crate) fn readable(&self) -> impl Iterator<Item = &ProjectId> {
        self.projects
            .iter()
            .filter(|(_, granted)| granted.contains(&Access::Read))
            .map(|(project, _)| project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Policy, PolicyError> {
        Policy::parse(text.as_bytes())
    }

    #[test]
    fn a_policy_names_projects_and_what_each_bot_may_do_there() {
        let policy = parse(
            r#"{"format":1,"revision":3,"bots":{"green":{"launch_budget":2,
                "projects":{"p-green":["read","launch"],"p-common":["read"]}}}}"#,
        )
        .expect("valid");
        let green = policy.bot(&BotId::new("green")).expect("green");
        let common = ProjectId::parse("p-common").expect("id");
        assert!(green.may(&common, Access::Read));
        assert!(!green.may(&common, Access::Launch));
        assert_eq!(green.launch_budget, 2);
        assert_eq!(policy.revision(), 3);
        assert!(policy.bot(&BotId::new("blue")).is_none());
    }

    #[test]
    fn anything_unexpected_makes_the_whole_file_invalid() {
        for text in [
            "",
            "{",
            r#"{"format":2,"revision":1,"bots":{}}"#,
            r#"{"format":1,"bots":{}}"#,
            r#"{"format":1,"revision":1,"bots":{},"extra":1}"#,
            r#"{"format":1,"revision":1,"bots":{"g":{"launch_budget":1,"projects":{},"x":1}}}"#,
            r#"{"format":1,"revision":1,"bots":{"g":{"launch_budget":-1,"projects":{}}}}"#,
            r#"{"format":1,"revision":1,"bots":{"g":{"launch_budget":1,"projects":{"../p":["read"]}}}}"#,
            r#"{"format":1,"revision":1,"bots":{"g":{"launch_budget":1,"projects":{"p":["write"]}}}}"#,
            r#"{"format":1,"revision":1,"bots":{"":{"launch_budget":1,"projects":{}}}}"#,
            r#"{"format":1,"revision":1,"bots":{"g.x":{"launch_budget":1,"projects":{}}}}"#,
            r#"{"format":1,"revision":1,"bots":{"-g":{"launch_budget":1,"projects":{}}}}"#,
            r#"{"format":1,"revision":1,"bots":{"g/x":{"launch_budget":1,"projects":{}}}}"#,
            r#"{"format":1,"revision":1,"revision":2,"bots":{}}"#,
            r#"{"format":1,"revision":1,"bots":{"g":{"launch_budget":1,"launch_budget":2,"projects":{}}}}"#,
            r#"{"format":1,"revision":1,"bots":{"g":{"launch_budget":1,"projects":{"-p":["read"]}}}}"#,
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_repeated_bot_or_project_reads_as_its_last_entry() {
        let policy = parse(
            r#"{"format":1,"revision":1,"bots":{
                "g":{"launch_budget":5,"projects":{"p":["launch"]}},
                "g":{"launch_budget":1,"projects":{"p":["launch"],"p":["read"]}}}}"#,
        )
        .expect("valid");
        let green = policy.bot(&BotId::new("g")).expect("g");
        let p = ProjectId::parse("p").expect("id");
        assert_eq!(green.launch_budget, 1);
        assert!(green.may(&p, Access::Read) && !green.may(&p, Access::Launch));
    }

    #[test]
    fn two_bots_whose_names_differ_only_in_case_are_refused() {
        // On a filesystem that ignores case, `Green` and `green` would share one namespace.
        let bots = |names: &[&str]| {
            let entries: Vec<String> = names
                .iter()
                .map(|n| format!(r#""{n}":{{"launch_budget":1,"projects":{{}}}}"#))
                .collect();
            parse(&format!(
                r#"{{"format":1,"revision":1,"bots":{{{}}}}}"#,
                entries.join(",")
            ))
        };
        for names in [&["Green", "green"][..], &["a-B_1", "A-b_1", "x"]] {
            let refused = bots(names);
            // Both names, quoted.
            let quoted = |why: &str| names[..2].iter().all(|n| why.contains(&format!("{n:?}")));
            assert!(
                matches!(&refused, Err(PolicyError::Invalid(why)) if why.contains("case") && quoted(why)),
                "{names:?}: {refused:?}"
            );
        }
        assert!(bots(&["Green", "blue"]).is_ok());
        assert!(bots(&["green", "green-1"]).is_ok());
    }

    #[test]
    fn a_joined_bot_has_its_rule_alone_whatever_the_file_says_of_its_name() {
        let file = parse(
            r#"{"format":1,"revision":3,"bots":{
                "green":{"launch_budget":2,"projects":{"p":["read"]}},
                "Pipa":{"launch_budget":9,"projects":{"p":["read","launch"]},
                        "git":{"mode":"own_branches"}}}}"#,
        )
        .expect("valid");
        let rules = [
            (BotId::new("pipa"), GitMode::ApprovePush),
            (BotId::new("solo"), GitMode::OwnBranches),
        ];
        let joined = file.joined(41, &rules).expect("joins");
        assert_eq!((file.revision(), joined.revision()), (3, 41));
        let pipa = joined.bot(&BotId::new("pipa")).expect("pipa");
        assert_eq!((pipa.launch_budget, pipa.projects.len()), (0, 0));
        assert!(matches!(pipa.git, GitRule::ApprovePush { .. }));
        assert!(joined.bot(&BotId::new("Pipa")).is_none());
        assert_eq!(joined.publishing_alone(), [&BotId::new("solo")]);
        let green = joined.bot(&BotId::new("green")).expect("green");
        assert_eq!((green.launch_budget, green.projects.len()), (2, 1));
        assert!(
            file.joined(1, &[(BotId::new("../x"), GitMode::Approve)])
                .is_err()
        );
    }

    #[test]
    fn revisions_take_a_newer_file_and_never_an_older_or_a_changed_one() {
        let of = |revision: u64, budget: u32| {
            parse(&format!(
                r#"{{"format":1,"revision":{revision},"bots":{{"g":{{"launch_budget":{budget},"projects":{{}}}}}}}}"#
            ))
            .expect("valid")
        };
        let mut seen = Revisions::default();
        for (revision, budget, taken) in [
            (5, 1, true),
            (5, 1, true),
            (5, 2, false),
            (4, 1, false),
            (6, 2, true),
            (5, 1, false),
        ] {
            let found = seen.take(&of(revision, budget));
            assert_eq!(found.is_ok(), taken, "{revision} {budget}: {found:?}");
        }
    }

    /// Reads in a thread, so a read that blocks fails the test instead of hanging it.
    fn read_soon(path: &Path) -> Result<Policy, PolicyError> {
        let path = path.to_owned();
        let (done, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(Policy::read(&path)));
        result
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the read returns")
    }

    #[test]
    fn only_a_regular_file_within_the_bound_is_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let valid = r#"{"format":1,"revision":1,"bots":{}}"#;
        let file = dir.path().join("policy.json");
        std::fs::write(&file, valid).expect("write");
        assert!(read_soon(&file).is_ok());

        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&file, &link).expect("symlink");
        assert!(matches!(read_soon(&link), Err(PolicyError::NotAFile)));

        let fifo = dir.path().join("fifo.json");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
            0,
        )
        .expect("mkfifo");
        assert!(matches!(read_soon(&fifo), Err(PolicyError::NotAFile)));

        assert!(matches!(read_soon(dir.path()), Err(PolicyError::NotAFile)));

        let mut padded = valid.as_bytes().to_vec();
        padded.resize(usize::try_from(MAX_POLICY_FILE).expect("fits"), b' ');
        std::fs::write(&file, &padded).expect("write");
        assert!(read_soon(&file).is_ok(), "a file of exactly the bound");
        padded.push(b' ');
        std::fs::write(&file, &padded).expect("write");
        assert!(matches!(read_soon(&file), Err(PolicyError::TooLarge)));
    }
}
