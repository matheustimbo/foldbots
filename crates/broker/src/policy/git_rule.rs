//! A bot's git rule: which of its imports and publishes go through without the owner.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::PolicyError;
use crate::git::{BranchName, GitAction, MAX_BRANCH_PARTS, Namespace, RemoteName};

/// The most refs a bot may have in its namespace before a free import that adds one waits, when
/// the policy names no `max_refs`.
pub const DEFAULT_MAX_REFS: usize = 256;
/// The bytes a bot's free imports may bring in 24 hours before the next waits, when the policy
/// names no `free_import_bytes_per_day`. An import's bytes count once its pack is in the owner's
/// store, so the import that passes the budget, and any of the bot's running beside it, still
/// land. The count is kept in memory only: a broker restart forgets it.
pub const DEFAULT_FREE_IMPORT_BYTES_PER_DAY: u64 = 2 * 1024 * 1024 * 1024;

/// The owner's choice for one bot. The default, when the policy names none, is [`GitMode::Approve`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitMode {
    /// Every import and every publish needs the owner's grant.
    #[default]
    Approve,
    /// Imports into the bot's namespace go through within the bot's budget; every publish needs a
    /// grant.
    ApprovePush,
    /// Imports go through within the bot's budget, and so do publishes to a branch under the bot's
    /// prefix on a remote the rule names that bring no protected change the owner's branches do
    /// not have. Anything else needs a grant.
    OwnBranches,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GitFile {
    mode: GitMode,
    #[serde(default)]
    prefix: Option<String>,
    #[serde(default)]
    remotes: Option<BTreeSet<RemoteName>>,
    #[serde(default)]
    max_refs: Option<usize>,
    #[serde(default)]
    free_import_bytes_per_day: Option<u64>,
}

/// What free imports may take of the owner's repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Budget {
    pub(crate) max_refs: usize,
    pub(crate) free_bytes_per_day: u64,
}

/// A parsed rule. A prefix, remotes and a budget exist only where they mean something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GitRule {
    Approve,
    ApprovePush {
        budget: Budget,
    },
    OwnBranches {
        /// A branch name followed by `/`.
        prefix: String,
        remotes: BTreeSet<RemoteName>,
        budget: Budget,
    },
}

/// What the broker read from the git port, when the rule may free a call, before it decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    Import {
        namespace: Namespace,
        /// The bytes the bot's free imports brought in the last 24 hours.
        spent: u64,
    },
    Publish {
        /// The protected changes the commit brings that the owner's branches do not have.
        unseen: Vec<String>,
    },
}

impl GitRule {
    /// The rule for bot `bot` whose entry names `mode` and nothing else.
    pub(super) fn of(bot: &str, mode: GitMode) -> Result<Self, PolicyError> {
        let file = GitFile {
            mode,
            prefix: None,
            remotes: None,
            max_refs: None,
            free_import_bytes_per_day: None,
        };
        Self::parse(bot, Some(file))
    }

    /// The rule for bot `bot` from its policy entry, [`GitRule::Approve`] when there is none.
    pub(super) fn parse(bot: &str, file: Option<GitFile>) -> Result<Self, PolicyError> {
        let Some(file) = file else {
            return Ok(Self::Approve);
        };
        let invalid = |why: &str| PolicyError::Invalid(format!("bot {bot:?}: {why}"));
        let budget = Budget {
            max_refs: file.max_refs.unwrap_or(DEFAULT_MAX_REFS),
            free_bytes_per_day: file
                .free_import_bytes_per_day
                .unwrap_or(DEFAULT_FREE_IMPORT_BYTES_PER_DAY),
        };
        match file.mode {
            GitMode::OwnBranches => {
                let prefix = file.prefix.unwrap_or_else(|| format!("foldbots/{bot}/"));
                let named = prefix
                    .strip_suffix('/')
                    .and_then(|p| BranchName::parse(p).ok());
                if !named.is_some_and(|p| p.as_str().split('/').count() < MAX_BRANCH_PARTS) {
                    return Err(invalid(
                        "the git prefix is not a branch name followed by '/'",
                    ));
                }
                Ok(Self::OwnBranches {
                    prefix,
                    remotes: file.remotes.unwrap_or_default(),
                    budget,
                })
            }
            mode if file.prefix.is_some() || file.remotes.is_some() => Err(invalid(&format!(
                "a git prefix or remotes mean nothing in mode {mode:?}"
            ))),
            GitMode::ApprovePush => Ok(Self::ApprovePush { budget }),
            GitMode::Approve
                if file.max_refs.is_some() || file.free_import_bytes_per_day.is_some() =>
            {
                Err(invalid(
                    "max_refs or free_import_bytes_per_day mean nothing in mode Approve",
                ))
            }
            GitMode::Approve => Ok(Self::Approve),
        }
    }

    /// Whether the rule's mode lets `action` through without a grant, before the port is asked
    /// anything. Nothing forced ever goes through.
    pub(crate) fn may_free(&self, action: &GitAction) -> bool {
        match (self, action) {
            (Self::Approve, _) | (Self::ApprovePush { .. }, GitAction::Publish(_)) => false,
            (Self::ApprovePush { .. } | Self::OwnBranches { .. }, GitAction::Import(import)) => {
                !import.force
            }
            (
                Self::OwnBranches {
                    prefix, remotes, ..
                },
                GitAction::Publish(publish),
            ) => {
                !publish.force
                    && remotes.contains(&publish.remote)
                    && publish.target.as_str().starts_with(prefix.as_str())
            }
        }
    }

    /// Whether `action` goes through without a grant, given what the port said: a free import
    /// within the bot's budget, a free publish that brings no protected change the owner's
    /// branches lack.
    pub(crate) fn free(&self, action: &GitAction, seen: Option<&Seen>) -> bool {
        let budget = match self {
            Self::Approve => return false,
            Self::ApprovePush { budget } | Self::OwnBranches { budget, .. } => budget,
        };
        self.may_free(action)
            && match (action, seen) {
                (GitAction::Import(_), Some(Seen::Import { namespace, spent })) => {
                    (namespace.has_branch || namespace.refs < budget.max_refs)
                        && *spent < budget.free_bytes_per_day
                }
                (GitAction::Publish(_), Some(Seen::Publish { unseen })) => unseen.is_empty(),
                _ => false,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::Policy;
    use node::BotId;

    const DEFAULT_BUDGET: Budget = Budget {
        max_refs: DEFAULT_MAX_REFS,
        free_bytes_per_day: DEFAULT_FREE_IMPORT_BYTES_PER_DAY,
    };

    fn rule(git: &str) -> Result<GitRule, PolicyError> {
        let text = format!(
            r#"{{"format":1,"revision":1,"bots":{{"green":{{"launch_budget":0,"projects":{{}}{git}}}}}}}"#
        );
        Policy::parse(text.as_bytes())
            .map(|policy| policy.bot(&BotId::new("green")).expect("green").git.clone())
    }

    #[test]
    fn a_bot_with_no_git_rule_needs_the_owner_for_everything() {
        assert_eq!(rule("").expect("valid"), GitRule::Approve);
    }

    #[test]
    fn own_branches_defaults_to_the_bots_own_prefix_and_no_remote() {
        assert_eq!(
            rule(r#","git":{"mode":"own_branches"}"#).expect("valid"),
            GitRule::OwnBranches {
                prefix: "foldbots/green/".into(),
                remotes: BTreeSet::new(),
                budget: DEFAULT_BUDGET,
            }
        );
        assert_eq!(
            rule(r#","git":{"mode":"own_branches","prefix":"bots/g/","remotes":["origin"]}"#)
                .expect("valid"),
            GitRule::OwnBranches {
                prefix: "bots/g/".into(),
                remotes: [RemoteName::parse("origin").expect("name")].into(),
                budget: DEFAULT_BUDGET,
            }
        );
        assert_eq!(
            rule(r#","git":{"mode":"approve_push"}"#).expect("valid"),
            GitRule::ApprovePush {
                budget: DEFAULT_BUDGET
            }
        );
        assert_eq!(
            rule(r#","git":{"mode":"approve_push","max_refs":3,"free_import_bytes_per_day":9}"#)
                .expect("valid"),
            GitRule::ApprovePush {
                budget: Budget {
                    max_refs: 3,
                    free_bytes_per_day: 9
                }
            }
        );
    }

    #[test]
    fn a_rule_that_cannot_mean_what_it_says_makes_the_file_invalid() {
        for git in [
            r#","git":{}"#,
            r#","git":{"mode":"push"}"#,
            r#","git":{"mode":"approve","prefix":"x/"}"#,
            r#","git":{"mode":"approve_push","remotes":["origin"]}"#,
            r#","git":{"mode":"own_branches","prefix":"x"}"#,
            r#","git":{"mode":"own_branches","prefix":"/"}"#,
            r#","git":{"mode":"own_branches","prefix":"../x/"}"#,
            r#","git":{"mode":"own_branches","prefix":"a/b/c/d/e/f/g/h/"}"#,
            r#","git":{"mode":"own_branches","remotes":["-o"]}"#,
            r#","git":{"mode":"own_branches","extra":1}"#,
            r#","git":{"mode":"approve","max_refs":1}"#,
            r#","git":{"mode":"approve","free_import_bytes_per_day":1}"#,
            r#","git":{"mode":"approve_push","max_refs":-1}"#,
        ] {
            assert!(rule(git).is_err(), "{git}");
        }
    }
}
