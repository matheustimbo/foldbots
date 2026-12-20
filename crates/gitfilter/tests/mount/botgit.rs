//! The bot's git directory on the host: no folder of it is a repository to git, by any path.

use super::*;

/// A repository-shaped folder whose config runs `program` from a work tree: what the bot writes
/// into `dir`, its git directory or a folder inside it, as it sees it.
fn repository_config(lab: &Lab, dir: &Path, program: &Path) -> Vec<Result<(), Errno>> {
    let config = format!(
        "[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = {}\n\tfsmonitor = {}\n",
        lab.project.display(),
        program.display()
    );
    let mk = |rel: &str| match rustix::fs::mkdir(dir.join(rel), Mode::from_raw_mode(0o755)) {
        Err(Errno::EXIST) => Ok(()),
        other => other,
    };
    vec![
        mk("objects"),
        mk("refs"),
        fs::write(dir.join("HEAD"), "ref: refs/heads/main\n").map_err(errno),
        fs::write(dir.join("config"), config).map_err(errno),
    ]
}

/// The bot links a folder of the work tree to its own git directory, on the host's path, and
/// writes a config there that runs its program. The owner's git, run in that folder or in the
/// bot's git directory itself, takes it as a repository and runs the program, unless no folder
/// of the bot's git directory holds a `HEAD` on disk. The same for a folder the bot makes
/// inside its git directory.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn the_bot_s_git_directory_is_no_repository_on_the_host() {
    for at_filter in [false, true] {
        let lab = Lab::new();
        let filter = at_filter.then(|| lab.filter(&[]));
        let (p, g) = if at_filter {
            (lab.mnt.clone(), lab.mnt.join(".git"))
        } else {
            (lab.project.clone(), lab.botgit.clone())
        };
        let mut seen = Vec::new();
        for (label, dir, link, target) in [
            ("botgit-root", g.clone(), "docs", "../botgit"),
            ("botgit-nested", g.join("x"), "docs2", "../botgit/x"),
        ] {
            let program = format!(".lab-{label}.sh");
            plant(&lab, &p.join(&program), label);
            if !dir.exists() {
                seen.push(rustix::fs::mkdir(&dir, Mode::from_raw_mode(0o755)));
            }
            seen.extend(repository_config(&lab, &dir, &lab.project.join(&program)));
            seen.push(rustix::fs::symlink(target, p.join(link)));
        }
        if let Some(filter) = filter {
            filter.stop();
        }
        assert!(
            seen.iter().all(Result::is_ok),
            "at_filter {at_filter}: {seen:?}"
        );
        for dir in [
            lab.project.join("docs"),
            lab.project.join("docs2"),
            lab.botgit.clone(),
            lab.botgit.join("x"),
        ] {
            lab.git(&dir, ["status"]);
        }
        let fired = lab.fired(HOST);
        if at_filter {
            assert_eq!(
                fired,
                Default::default(),
                "the owner's git ran the bot's program"
            );
        } else {
            assert_eq!(
                fired,
                ["botgit-nested", "botgit-root"]
                    .map(String::from)
                    .into_iter()
                    .collect(),
                "control"
            );
        }
    }
}

/// After the bot's history work through the mount, no entry named `HEAD` is left on disk in its
/// git directory, and git on the host takes none of its folders as a repository.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn a_history_run_leaves_no_head_on_disk() {
    let lab = Lab::new();
    let filter = lab.filter(&[]);
    let m = lab.mnt.as_path();
    let wt = lab.root.join("tmp/wt");
    lab.bot_git_ok(&["init", "-q"]);
    lab.bot_git_ok(&["init", "-q", "--bare", ".git/nested.git"]);
    fs::write(m.join("d1.txt"), "d1\n").unwrap();
    lab.bot_git_ok(&["add", "d1.txt"]);
    lab.bot_git_ok(&["commit", "-q", "-m", "d1"]);
    lab.bot_git_ok(&["branch", "d1-branch"]);
    lab.bot_git_ok(&["worktree", "add", "-q", wt.to_str().unwrap(), "d1-branch"]);
    lab.bot_git_ok(&["-C", wt.to_str().unwrap(), "status", "--porcelain"]);
    lab.bot_git_ok(&["gc", "-q", "--prune=now"]);
    let head = lab.bot_git_ok(&["symbolic-ref", "HEAD"]);
    let listed: Vec<_> = fs::read_dir(m.join(".git"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n == "HEAD" || n == STORED_HEAD)
        .collect();
    let stored = fs::symlink_metadata(m.join(".git").join(STORED_HEAD)).map_err(errno);
    filter.stop();
    assert_eq!(head.trim(), "refs/heads/main");
    assert_eq!(
        listed,
        ["HEAD"],
        "the mount shows HEAD and never the stored name"
    );
    assert_eq!(
        stored.err(),
        Some(Errno::NOENT),
        "the stored name does not exist for the bot"
    );
    let (heads, repos) = support::heads_and_repositories(&lab.botgit, &lab.root);
    assert_eq!(heads, Vec::<std::path::PathBuf>::new());
    assert_eq!(repos, Vec::<std::path::PathBuf>::new());
    assert!(lab.botgit.join(STORED_HEAD).is_file());
    assert!(lab.botgit.join("worktrees/wt").join(STORED_HEAD).is_file());
    assert!(lab.botgit.join("nested.git").join(STORED_HEAD).is_file());
}
