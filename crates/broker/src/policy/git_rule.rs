//! A bot's git rule: which of its imports and publishes go through without the owner.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::PolicyError;
use crate::git::{BranchName, GitAction, MAX_BRANCH_PARTS, RemoteName};

/// The owner's choice for one bot. The default, when the policy names none, is [`GitMode::Approve`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitMode {
    /// Every import and every publish needs the owner's grant.
    #[default]
    Approve,
    /// Imports into the bot's namespace go through; every publish needs a grant.
    ApprovePush,
    /// Imports go through, and so do publishes to a branch under the bot's prefix on a remote the
    /// rule names. Anything else needs a grant.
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
}

/// A parsed rule. A prefix and remotes exist only where they mean something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GitRule {
    Approve,
    ApprovePush,
    OwnBranches {
        /// A branch name followed by `/`.
        prefix: String,
        remotes: BTreeSet<RemoteName>,
    },
}

impl GitRule {
    /// The rule for bot `bot` from its policy entry, [`GitRule::Approve`] when there is none.
    pub(super) fn parse(bot: &str, file: Option<GitFile>) -> Result<Self, PolicyError> {
        let Some(file) = file else {
            return Ok(Self::Approve);
        };
        let invalid = |why: &str| PolicyError::Invalid(format!("bot {bot:?}: {why}"));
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
                })
            }
            mode if file.prefix.is_some() || file.remotes.is_some() => Err(invalid(&format!(
                "a git prefix or remotes mean nothing in mode {mode:?}"
            ))),
            GitMode::Approve => Ok(Self::Approve),
            GitMode::ApprovePush => Ok(Self::ApprovePush),
        }
    }

    /// Whether `action` goes through without a grant. Nothing forced ever does.
    pub(crate) fn free(&self, action: &GitAction) -> bool {
        match (self, action) {
            (Self::Approve, _) | (Self::ApprovePush, GitAction::Publish(_)) => false,
            (Self::ApprovePush | Self::OwnBranches { .. }, GitAction::Import(import)) => {
                !import.force
            }
            (Self::OwnBranches { prefix, remotes }, GitAction::Publish(publish)) => {
                !publish.force
                    && remotes.contains(&publish.remote)
                    && publish.target.as_str().starts_with(prefix.as_str())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::Policy;
    use node::BotId;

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
                remotes: BTreeSet::new()
            }
        );
        assert_eq!(
            rule(r#","git":{"mode":"own_branches","prefix":"bots/g/","remotes":["origin"]}"#)
                .expect("valid"),
            GitRule::OwnBranches {
                prefix: "bots/g/".into(),
                remotes: [RemoteName::parse("origin").expect("name")].into()
            }
        );
        assert_eq!(
            rule(r#","git":{"mode":"approve_push"}"#).expect("valid"),
            GitRule::ApprovePush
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
        ] {
            assert!(rule(git).is_err(), "{git}");
        }
    }
}
