//! The git rule's lab: a policy with the git rule given, the requests a bot can make, and what
//! the fake port recorded.

use std::time::Duration;

use broker::{BranchName, CommitId, GitAction, Import, ProjectId, Publish, RemoteName};
use serde_json::{Value, json};

use super::FakeGit;

pub const HOUR: Duration = Duration::from_secs(3600);

pub fn policy(git: Option<Value>) -> Value {
    let mut green = json!({ "launch_budget": 0, "projects": { "p-green": ["read"] } });
    if let Some(git) = git {
        green["git"] = git;
    }
    json!({ "format": 1, "revision": 1, "bots": {
        "green": green,
        "blue": { "launch_budget": 0, "projects": { "p-green": ["read"] } },
    } })
}

pub fn project() -> ProjectId {
    ProjectId::parse("p-green").expect("id")
}

pub fn branch(name: &str) -> BranchName {
    BranchName::parse(name).expect("branch")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Approve,
    ApprovePush,
    OwnBranches,
}

impl Mode {
    pub fn rule(self) -> Value {
        match self {
            Mode::Approve => json!({ "mode": "approve" }),
            Mode::ApprovePush => json!({ "mode": "approve_push" }),
            Mode::OwnBranches => json!({ "mode": "own_branches", "remotes": ["origin"] }),
        }
    }
}

/// One request a bot can make, as tool arguments and as the action a grant names.
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    Import,
    ImportForced,
    /// A branch under the bot's prefix, on a remote its rule names.
    PublishOwn,
    /// A branch outside the bot's prefix.
    PublishOther,
    /// A branch under the prefix, on a remote the rule does not name.
    PublishOwnElsewhere,
    PublishOwnForced,
}

impl Ask {
    pub const ALL: [Ask; 6] = [
        Ask::Import,
        Ask::ImportForced,
        Ask::PublishOwn,
        Ask::PublishOther,
        Ask::PublishOwnElsewhere,
        Ask::PublishOwnForced,
    ];

    pub fn tool(self) -> &'static str {
        match self {
            Ask::Import | Ask::ImportForced => "git_import",
            _ => "git_publish",
        }
    }

    pub fn target(self) -> &'static str {
        match self {
            Ask::PublishOther => "main",
            _ => "foldbots/green/work",
        }
    }

    pub fn remote(self) -> &'static str {
        match self {
            Ask::PublishOwnElsewhere => "upstream",
            _ => "origin",
        }
    }

    pub fn forced(self) -> bool {
        matches!(self, Ask::ImportForced | Ask::PublishOwnForced)
    }

    pub fn args(self, authorization: Option<&str>) -> Value {
        let mut args = json!({ "projectId": "p-green", "branch": "work", "force": self.forced() });
        if self.tool() == "git_publish" {
            args["remote"] = json!(self.remote());
            args["target"] = json!(self.target());
        }
        if let Some(id) = authorization {
            args["authorization"] = json!(id);
        }
        args
    }

    pub fn action(self, commit: CommitId) -> GitAction {
        match self.tool() {
            "git_import" => GitAction::Import(Import {
                branch: branch("work"),
                commit,
                force: self.forced(),
            }),
            _ => GitAction::Publish(Publish {
                branch: branch("work"),
                commit,
                remote: RemoteName::parse(self.remote()).expect("remote"),
                target: branch(self.target()),
                force: self.forced(),
            }),
        }
    }

    /// Whether `mode` lets it through with no grant.
    pub fn free_under(self, mode: Mode) -> bool {
        match (mode, self) {
            (Mode::Approve, _) => false,
            (Mode::ApprovePush, ask) => matches!(ask, Ask::Import),
            (Mode::OwnBranches, ask) => matches!(ask, Ask::Import | Ask::PublishOwn),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Grant {
    Absent,
    /// For exactly this request.
    Present,
    /// For the same request with another commit.
    OtherCommit,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Waits,
    Refused,
}

pub fn effects(git: &FakeGit) -> usize {
    git.imports().len() + git.publishes().len()
}
