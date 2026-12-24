#![allow(clippy::unwrap_used)]

use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;
use FolderProblem::*;

/// Looks at `home`, and into none of the places `bots`.
fn look_at(home: &Path, bots: Vec<PathBuf>, bound: links::Bound) -> Found {
    let but = But {
        bots,
        ..But::default()
    };
    links::look(home, &but, bound, &Default::default())
}

/// A made-up home.
struct Home {
    /// Removes it when dropped.
    _root: tempfile::TempDir,
    root: PathBuf,
    never: Vec<(String, PathBuf)>,
    taken: Vec<(String, PathBuf)>,
}

impl Home {
    fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let home = Home {
            _root: dir,
            root,
            never: Vec::new(),
            taken: Vec::new(),
        };
        home.dir("Projetos/cartazes/fontes");
        home
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn at(&self, path: &str) -> PathBuf {
        self.home().join(path)
    }

    fn dir(&self, path: &str) -> PathBuf {
        let at = self.at(path);
        std::fs::create_dir_all(&at).unwrap();
        at
    }

    fn file(&self, path: &str, text: &str) {
        let at = self.at(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    fn link(&self, from: &str, to: &Path) {
        let at = self.at(from);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        symlink(to, at).unwrap();
    }

    fn mode(&self, path: &str, mode: u32) {
        std::fs::set_permissions(self.at(path), PermissionsExt::from_mode(mode)).unwrap();
    }

    fn git(&self, at: &str, args: &[&str]) {
        let out = Command::new("/usr/bin/git")
            .env_clear()
            .env("HOME", self.root.join("no-home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "user.name=lab", "-c", "user.email=lab@lab.invalid"])
            .args(["-c", "protocol.file.allow=always", "-C"])
            .arg(self.at(at))
            .args(args)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "git {args:?}: {said}");
    }

    /// A repository with one commit.
    fn repository(&self, path: &str) {
        self.dir(path);
        self.git(path, &["init", "-q", "-b", "main"]);
        self.git(path, &["commit", "-q", "--allow-empty", "-m", "one"]);
    }

    fn ground(&self) -> Ground {
        self.ground_within(BOUND)
    }

    fn ground_within(&self, bound: links::Bound) -> Ground {
        let plan = Plan {
            home: self.home(),
            never: self.never.clone(),
            taken: self.taken.clone(),
        };
        Ground::new(plan, &look_at(&self.home(), Vec::new(), bound)).unwrap()
    }

    /// How a list of the folder that holds `path` shows it.
    fn shown(&self, path: &str) -> Option<FolderIs> {
        let (holder, name) = match path.rsplit_once('/') {
            Some((holder, name)) => (Some(holder), name),
            None => (None, path),
        };
        let (folders, more) = self.list(holder).unwrap();
        assert!(!more);
        let mut found = folders.into_iter().filter(|folder| folder.name == name);
        let is = found.next().map(|folder| folder.is);
        assert_eq!(found.next(), None, "{path} is listed twice");
        is
    }

    fn list(&self, path: Option<&str>) -> Result<Page, Unfit> {
        let until = Instant::now() + Duration::from_secs(60);
        Ok(self.ground().list(path, None, until)?.expect("in time"))
    }

    /// `path` is not shown, opened, taken, or a place for a new folder, each for `problem`; nor is a
    /// folder inside it.
    #[track_caller]
    fn never(&self, path: &str, problem: FolderProblem) {
        let inside = format!("{path}/inside");
        self.dir(&inside);
        assert_eq!(
            self.shown_if_its_holder_opens(path),
            None,
            "{path} is listed"
        );
        for path in [path, inside.as_str()] {
            self.closed(path, problem);
        }
    }

    fn shown_if_its_holder_opens(&self, path: &str) -> Option<FolderIs> {
        let holder = path.rsplit_once('/').map(|(holder, _)| holder);
        self.list(holder).ok()?;
        self.shown(path)
    }

    /// `path`, typed, is refused for `problem` in each way it can be asked for.
    #[track_caller]
    fn closed(&self, path: &str, problem: FolderProblem) {
        let ground = self.ground();
        let said = |no: Unfit| no.problem;
        let taken = ground.fit(path).map_err(said);
        assert_eq!(taken.unwrap_err(), problem, "{path} was taken");
        let opened = self.list(Some(path)).map_err(said);
        assert_eq!(opened.unwrap_err(), problem, "{path} was opened");
        let made = ground.room_at(&format!("{path}/new")).map_err(said);
        assert_eq!(made.unwrap_err(), problem, "a folder in {path}");
    }

    /// `path` can be opened and not chosen.
    #[track_caller]
    fn only_opens(&self, path: &str) {
        assert_eq!(self.shown(path), Some(FolderIs::OpenOnly), "{path}");
        self.list(Some(path)).unwrap();
        assert_eq!(self.ground().fit(path).unwrap_err().problem, NotAllowed);
    }

    /// `path` is shown as any other, and refused once a bot is to have it, with `why`.
    #[track_caller]
    fn refused_when_taken(&self, path: &str, why: &str) {
        assert_eq!(self.shown(path), Some(FolderIs::Free), "{path}");
        self.list(Some(path)).unwrap();
        let no = self.ground().fit(path).unwrap_err();
        assert_eq!(no.problem, NotAllowed, "{path}");
        assert!(no.why.contains(why), "{path}: {}", no.why);
    }

    #[track_caller]
    fn free(&self, path: &str) {
        assert_eq!(self.shown(path), Some(FolderIs::Free), "{path}");
        let fit = self.ground().fit(path).unwrap();
        assert_eq!(fit.path, self.at(path));
    }

    /// Nothing may work in `path`, and the one that holds it can be opened alone.
    #[track_caller]
    fn never_and_its_holder_opens(&self, path: &str) {
        self.never(path, NotAllowed);
        self.only_opens(path.rsplit_once('/').unwrap().0);
    }
}

#[test]
fn an_ordinary_folder_is_shown_and_taken() {
    let home = Home::new();
    home.free("Projetos/cartazes");
    home.free("Projetos/cartazes/fontes");
    home.dir("Música e ação/Ano 1");
    home.free("Música e ação/Ano 1");
}

#[test]
fn a_folder_of_the_first_level_is_opened_and_not_taken() {
    let home = Home::new();
    assert_eq!(home.shown("Projetos"), Some(FolderIs::OpenOnly));
    let ground = home.ground();
    assert_eq!(ground.fit("Projetos").unwrap_err().problem, TopFolder);
    assert_eq!(ground.room_at("Novo").unwrap_err().problem, TopFolder);
    assert_eq!(ground.fit("Nada").unwrap_err().problem, Missing);
    ground.room_at("Projetos/novo").unwrap();
}

// Never shown and never taken, a row a test.

#[test]
fn never_the_home_nor_what_holds_it() {
    let home = Home::new();
    let root = home.root.display().to_string();
    for path in ["", ".", "..", "/", "Projetos/..", "../home", &root] {
        home.closed(path, NotAllowed);
    }
}

#[test]
fn never_anything_outside_the_home() {
    let home = Home::new();
    std::fs::create_dir_all(home.root.join("disk/photos")).unwrap();
    let outside = home.root.join("disk/photos").display().to_string();
    for path in ["../disk/photos", "Projetos/../../disk/photos", &outside] {
        home.closed(path, NotAllowed);
    }
}

#[test]
fn never_a_hidden_folder_at_any_depth() {
    let home = Home::new();
    for path in [
        ".ssh",
        ".config",
        "Projetos/.cache",
        "Projetos/cartazes/.git",
    ] {
        // Not there yet, and it is told the same.
        home.closed(path, NotAllowed);
        home.closed(&format!("{path}/inside"), NotAllowed);
    }
    for path in [".ssh", ".config", "Projetos/.cache"] {
        home.never(path, NotAllowed);
    }
    // One that holds a hidden folder is a project like any other.
    home.dir("Projetos/cartazes/.claude");
    home.dir("Projetos/cartazes/.config");
    home.free("Projetos/cartazes");
}

/// Logins, FoldBots' own folders, the engine's, and those where the shell looks for programs all
/// reach the rule as paths; `config` and `tests/folders.rs` say which.
#[test]
fn never_what_is_named_as_never() {
    let mut home = Home::new();
    home.dir("Projetos/contas/claude");
    home.never = vec![("a login".into(), home.at("Projetos/contas/claude"))];
    home.never_and_its_holder_opens("Projetos/contas/claude");
    home.free("Projetos/cartazes");
    // Through a link that names it, too.
    home.link("Atalhos/x", &home.at("Projetos/contas/claude"));
    home.never = vec![("a login".into(), home.at("Atalhos/x"))];
    home.never_and_its_holder_opens("Projetos/contas/claude");
    // One that is not there yet still closes the folders that would hold it.
    home.never = vec![("the store".into(), home.at("Projetos/contas/later/store"))];
    home.only_opens("Projetos/contas");
}

#[test]
fn never_anything_when_the_home_is_in_what_is_never() {
    let mut home = Home::new();
    home.never = vec![("the disk".into(), home.root.clone())];
    assert_eq!(home.list(None).unwrap_err().problem, NotAllowed);
    home.closed("Projetos/cartazes", NotAllowed);
}

#[test]
fn never_another_bots_folder_nor_one_inside_or_around_it() {
    let mut home = Home::new();
    home.dir("Projetos/casa/obra/planta");
    home.taken = vec![("bia".into(), home.at("Projetos/casa/obra"))];
    let bot = Some("bia".to_owned());
    let taken = FolderIs::TakenByBot { bot: "bia".into() };
    assert_eq!(home.shown("Projetos/casa/obra"), Some(taken));
    for path in ["Projetos/casa/obra", "Projetos/casa/obra/planta"] {
        home.closed(path, TakenByBot);
        assert_eq!(home.ground().fit(path).unwrap_err().bot, bot);
    }
    // What is asked for inside it is told no more than that.
    home.closed("Projetos/casa/obra/nada", TakenByBot);
    assert_eq!(home.shown("Projetos/casa"), Some(FolderIs::HoldsBot));
    assert_eq!(home.shown("Projetos"), Some(FolderIs::HoldsBot));
    let around = home.ground().fit("Projetos/casa").unwrap_err();
    assert_eq!((around.problem, around.bot), (TakenByBot, bot));
    home.free("Projetos/cartazes");
}

#[test]
fn never_the_homes_folders_of_programs() {
    let home = Home::new();
    for path in ["bin", "go", "snap"] {
        home.never(path, NotAllowed);
        // Only the home's own are.
        home.dir(&format!("Projetos/{path}"));
        home.free(&format!("Projetos/{path}"));
    }
}

#[test]
fn a_bin_beside_its_libraries_is_one_set_of_programs() {
    let home = Home::new();
    for (beside, set) in [
        ("lib", true),
        ("pkg", true),
        ("packages", true),
        ("share", true),
        ("doc", false),
    ] {
        let holder = format!("Projetos/{beside}-set");
        let bin = home.dir(&format!("{holder}/bin"));
        home.dir(&format!("{holder}/{beside}"));
        let found = holds_programs(&bin);
        assert_eq!(found, set.then(|| home.at(&holder)), "{beside}");
    }
    let tools = home.dir("Projetos/tools");
    home.dir("Projetos/lib");
    assert_eq!(holds_programs(&tools), None);
}

#[test]
fn never_a_folder_a_hidden_file_of_the_home_links_to() {
    for from in [
        ".zshrc",
        ".config/nvim",
        ".config/fish/config.fish",
        ".config/systemd/user/app.service",
        ".config/systemd/user/default.target.wants/app.service",
        ".local/share/systemd/user/app.service",
        ".local/bin/tool",
        "bin",
        "bin/tool",
        // Inside a hidden folder, however deep.
        ".claude/settings.json",
        ".claude/hooks",
        ".ssh/config",
        ".gnupg/gpg-agent.conf",
        ".vim/vimrc",
        ".cargo/config.toml",
        ".bashrc.d/aliases",
        ".oh-my-zsh/custom/x.zsh",
        ".config/a/b/c.conf",
        ".config/fish/conf.d/x.fish",
        ".config/hypr/conf/x.conf",
        ".local/share/applications/x.desktop",
        ".nvm/versions/node/v22/lib/node_modules/tool",
    ] {
        let home = Home::new();
        home.dir("Projetos/dotfiles/zsh");
        home.free("Projetos/dotfiles");
        // To a folder, to a file in it, and to one that is not there.
        for to in ["", "/zshrc", "/not-there"] {
            home.file("Projetos/dotfiles/zsh/zshrc", "x");
            home.link(from, &home.at(&format!("Projetos/dotfiles/zsh{to}")));
            home.never_and_its_holder_opens("Projetos/dotfiles/zsh");
            std::fs::remove_file(home.at(from)).unwrap();
        }
        home.free("Projetos/cartazes");
    }
}

#[test]
fn never_a_folder_on_the_way_of_such_a_link() {
    let home = Home::new();
    home.file("Projetos/fim/zshrc", "x");
    home.link("Projetos/meio/zshrc", &home.at("Projetos/fim/zshrc"));
    home.link(".zshrc", Path::new("Projetos/meio/zshrc"));
    home.never("Projetos/meio", NotAllowed);
    home.never("Projetos/fim", NotAllowed);
    // A link of a file that is not hidden says nothing.
    home.link("leia-me", &home.at("Projetos/cartazes/leia-me"));
    home.free("Projetos/cartazes");
}

/// A hidden link to a folder that has a link: what that one leads to is read as well.
#[test]
fn never_a_folder_that_a_link_leads_to_through_another_folder() {
    for between in ["Projetos/dotfiles/claude", "../disk/claude"] {
        let home = Home::new();
        home.file("Projetos/outro/pacote/settings.json", "x");
        let file = home.at("Projetos/outro/pacote/settings.json");
        home.link(&format!("{between}/deep/settings.json"), &file);
        home.free("Projetos/outro/pacote");
        home.link(".claude", &home.at(between));
        home.never_and_its_holder_opens("Projetos/outro/pacote");
        home.free("Projetos/cartazes");
    }
}

#[test]
fn links_that_go_round_or_hold_every_folder_close_none() {
    let home = Home::new();
    home.link(".a/self", Path::new("../.a"));
    home.link(".a/loop", Path::new("loop"));
    home.link(".a/home", &home.home());
    home.link(".a/disk", Path::new("/"));
    home.free("Projetos/cartazes");
    // One to a folder of the first level closes all in it, and it is shown no more.
    home.link(".wine/Documents", &home.at("Projetos"));
    home.never("Projetos", NotAllowed);
    home.closed("Projetos/cartazes", NotAllowed);
}

/// What the look does not reach is refused: a home with more than it goes through gives no bot a
/// folder, and shows none.
#[test]
fn never_any_folder_while_where_the_links_lead_is_not_known() {
    let home = Home::new();
    home.dir(".a/b/c");
    home.file(".a/b/c/file", "x");
    let (entries, depth) = (5, 3);
    let all = home.ground_within(links::Bound { entries, depth });
    all.fit("Projetos/cartazes").unwrap();
    let top = home.at(".a").display().to_string();
    for (entries, depth, why) in [
        (
            4,
            3,
            format!("more than 4 files and folders, most of them in {top}."),
        ),
        (
            5,
            2,
            format!("{top} holds folders more than 2 deep, as in {top}/b"),
        ),
    ] {
        let ground = home.ground_within(links::Bound { entries, depth });
        let until = Instant::now() + Duration::from_secs(60);
        for no in [
            ground.fit("Projetos/cartazes").unwrap_err(),
            ground.room_at("Projetos/novo").unwrap_err(),
            ground.fresh("novo").unwrap_err(),
            ground.list(None, None, until).unwrap_err(),
            ground.list(Some("Projetos"), None, until).unwrap_err(),
        ] {
            assert_eq!(no.problem, CannotWork);
            assert!(no.why.contains(&why), "{}", no.why);
        }
    }
    assert!(!home.at("FoldBots").exists());
}

/// A folder the look cannot read is passed over only when the owner's programs cannot read it either, or
/// it went. Any other error leaves something unseen.
#[test]
fn an_error_on_the_way_is_not_an_empty_folder() {
    let home = Home::new();
    home.dir(".closed/in");
    home.link(".gone", Path::new("nowhere"));
    home.mode(".closed", 0o000);
    let seen = home.ground().fit("Projetos/cartazes").is_ok();
    home.mode(".closed", 0o700);
    assert!(seen);
    // Longer than any path the system takes, in folders each made from the one before.
    let name = "n".repeat(250);
    let mut at = open_folder(CWD, &home.dir(".long")).unwrap();
    for _ in 0..20 {
        mkdirat(&at, &*name, Mode::RWXU).unwrap();
        at = open_folder(&at, Path::new(&name)).unwrap();
    }
    let no = home.ground().fit("Projetos/cartazes").unwrap_err();
    assert_eq!(no.problem, CannotWork);
    assert!(no.why.contains("cannot look for links in"), "{}", no.why);
}

/// What was found is used for a minute. One that failed is not made again so soon for who only waits.
#[test]
fn what_a_look_found_is_good_for_a_while() {
    let home = Home::new();
    let ago = |seconds| {
        Instant::now()
            .checked_sub(Duration::from_secs(seconds))
            .unwrap()
    };
    let until = || Instant::now() + Duration::from_secs(60);
    let old: Found = Err("the last one".into());
    let links = Links::of(&home.home(), Looks::default());
    for (seconds, used) in [(50, true), (70, false)] {
        links.found(ago(seconds), Duration::ZERO, old.clone());
        assert_eq!(*links.by(until()).unwrap() == old, used, "{seconds} s ago");
    }
    for (seconds, used) in [(70, true), (590, true), (610, false)] {
        links.found(ago(seconds), Duration::ZERO, old.clone());
        assert_eq!(links.ready().is_some(), used, "{seconds} s ago");
        links.by(until()).unwrap();
    }
    links.found(ago(70), Duration::ZERO, Ok(BTreeSet::new()));
    assert!(links.ready().is_none(), "one that ended well is made again");
}

/// What a dear look found is used for longer, and never for more than an hour. One that failed is made again
/// sooner for who asks, who may have cured it.
#[test]
fn what_a_dear_look_found_is_good_for_longer() {
    let home = Home::new();
    let ago = |seconds| {
        Instant::now()
            .checked_sub(Duration::from_secs(seconds))
            .unwrap()
    };
    let until = || Instant::now() + Duration::from_secs(60);
    let links = Links::of(&home.home(), Looks::default());
    let well: Found = Ok(BTreeSet::from(["/the/last/one".into()]));
    let failed: Found = Err("the last one".into());
    for (found, took, seconds, used) in [
        (&well, 30, 590, true),
        (&well, 30, 610, false),
        (&well, 1000, 3500, true),
        (&well, 1000, 3700, false),
        (&failed, 10, 190, true),
        (&failed, 10, 210, false),
        (&failed, 1000, 590, true),
        (&failed, 1000, 610, false),
    ] {
        links.found(ago(seconds), Duration::from_secs(took), found.clone());
        let again = links.by(until()).unwrap();
        assert_eq!(
            *again == *found,
            used,
            "{took} s, {seconds} s ago: {found:?}"
        );
    }
    // Who asks by itself and again and again does so for a small part of the time.
    links.found(ago(700), Duration::from_secs(60), failed);
    assert!(links.ready().is_some());
}

/// A place a bot writes is known also when it is come to by another name, as on a disk that is mounted
/// twice.
#[test]
fn no_look_goes_into_a_bots_place_by_another_name() {
    let home = Home::new();
    home.dir(".bot");
    home.link(".bot/x", &home.at("Projetos"));
    home.link("named", &home.at(".bot"));
    for (but, found) in [(vec![], 1), (vec![home.at("named")], 0)] {
        let seen = look_at(&home.home(), but, BOUND).unwrap();
        assert_eq!(seen.len(), found, "{seen:?}");
    }
}

/// Only a path inside a hidden folder of the home, that leads to no settings and through no bot's place, may
/// be left out of the look.
#[test]
fn what_may_be_left_out_of_the_look() {
    let home = Home::new();
    for made in [
        ".config/deep",
        ".claude",
        ".agents/worktrees",
        ".bot/state/big",
        "x",
    ] {
        home.dir(made);
    }
    let disk = home.root.join("disk");
    for made in ["work", "real/ssh", "dots/vim", "bots"] {
        std::fs::create_dir_all(disk.join(made)).unwrap();
    }
    home.link(".ssh", &disk.join("real/ssh"));
    home.link(".vim", &disk.join("dots/vim"));
    let bots = [home.at(".bot/state"), disk.join("bots")];
    let at = |path: &Path| links::may_be_left_out(&home.home(), path, &bots);
    let refused = |path: &str, why: &str| {
        let no = at(&home.at(path)).expect_err(path);
        assert!(no.contains(why), "{path}: {no}");
    };
    home.link(".agents/artifacts", &disk.join("work"));
    for (path, end) in [
        (".agents/worktrees", home.at(".agents/worktrees")),
        (".agents/worktrees/", home.at(".agents/worktrees")),
        (".agents/artifacts", disk.join("work")),
        (".agents/not-there", home.at(".agents/not-there")),
    ] {
        assert_eq!(at(&home.at(path)), Ok(end), "{path}");
    }
    for path in [
        "",
        "Projetos/cartazes",
        "bin/x",
        ".agents",
        ".agents/",
        ".agents/../.config/deep",
    ] {
        refused(path, "not written as");
    }
    for path in [
        "/",
        ".agents/worktrees",
        disk.join("work").to_str().unwrap(),
    ] {
        assert!(at(Path::new(path)).is_err(), "{path}");
    }
    let settings = "in a folder of settings";
    for path in [
        ".config/deep",
        ".claude/projects",
        ".local/share",
        ".local/bin",
        ".local/share/applications/x",
        ".ssh/keys",
    ] {
        refused(path, settings);
    }
    for (name, to, why) in [
        ("home", home.home(), "leads to the home"),
        ("above", home.root.clone(), "leads to the home"),
        ("first", home.at(".agents"), "not inside a hidden one"),
        ("visible", home.at("Projetos"), "not inside a hidden one"),
        ("settings", home.at(".config/deep"), settings),
        ("ssh", disk.join("real/ssh"), settings),
        ("holds-ssh", disk.join("real"), settings),
        ("dots", disk.join("dots"), "what a hidden folder"),
        ("through", home.at(".bot/state/big"), "where a bot writes"),
        ("in-bots", disk.join("bots/x"), "where a bot writes"),
    ] {
        home.link(&format!(".agents/{name}"), &to);
        refused(&format!(".agents/{name}"), why);
    }
    // A folder by another name is the same folder.
    for (one, other, held) in [
        ("x/../.config", ".config/deep", true),
        (".config", "x/../.config/deep", true),
        ("x/../.config/deep", ".config", false),
    ] {
        assert_eq!(links::holds(&home.at(one), &home.at(other)), held, "{one}");
    }
}

/// A link into a folder left out closes all of it, and all of the one around it that is left out too: nobody
/// looked where it goes on in there.
#[test]
fn a_link_into_a_folder_left_out_closes_the_outermost() {
    let home = Home::new();
    home.dir("work/big/sub/deep");
    home.link(".config/x", &home.at("work/big/sub/deep"));
    let but = But {
        left_out: vec![home.at("work/big"), home.at("work/big/sub")],
        ..But::default()
    };
    let seen = links::look(&home.home(), &but, BOUND, &Default::default());
    assert_eq!(seen, Ok(BTreeSet::from([home.at("work/big")])));
}

/// Who asks does not wait longer than it says, and the look it began serves who asks next.
#[test]
fn a_look_for_links_goes_on_when_nobody_waits() {
    let home = Home::new();
    let links = Links::of(&home.home(), Looks::default());
    assert!(
        links
            .by(Instant::now() - Duration::from_millis(1))
            .is_none()
    );
    let until = || Instant::now() + Duration::from_secs(60);
    let first = links.by(until()).unwrap();
    assert_eq!(*first, Ok(BTreeSet::new()));
    assert!(std::sync::Arc::ptr_eq(&first, &links.by(until()).unwrap()));
}

/// One of these tells a copy of a home by itself. The folder is not shown, nor any in it.
#[test]
fn never_a_copy_of_a_home() {
    for key in [
        ".ssh/id_ed25519",
        ".ssh/work",
        ".gnupg",
        ".aws",
        ".kube",
        ".mozilla",
        ".claude.json",
        ".netrc",
        ".git-credentials",
        ".password-store",
        ".docker/config.json",
        ".claude/.credentials.json",
    ] {
        for folder in [true, false] {
            let home = Home::new();
            home.dir("Projetos/copias/casa");
            match folder {
                true => _ = home.dir(&format!("Projetos/copias/casa/{key}")),
                false => home.file(&format!("Projetos/copias/casa/{key}"), "x"),
            }
            home.never("Projetos/copias/casa", NotAllowed);
            let mark = key.strip_suffix("/id_ed25519").unwrap_or(key);
            let mark = mark.strip_suffix("/work").unwrap_or(mark);
            home.refused_when_taken("Projetos/copias", &format!("casa has {mark}"));
        }
    }
}

/// A startup file is in many projects as a sample, and so is a `.ssh` with no key. Two in one folder
/// are of a home.
#[test]
fn a_sample_of_a_startup_file_is_no_home() {
    let startup = [
        ".bashrc",
        ".zshrc",
        ".profile",
        ".bash_profile",
        ".zprofile",
    ];
    for (number, file) in startup.into_iter().enumerate() {
        let home = Home::new();
        home.file(&format!("Projetos/site/docker/{file}"), "x");
        home.free("Projetos/site");
        home.free("Projetos/site/docker");
        // Two, each in a folder of its own.
        let other = startup[(number + 1) % startup.len()];
        home.file(&format!("Projetos/site/{other}"), "x");
        home.free("Projetos/site");
        home.file(&format!("Projetos/site/docker/{other}"), "x");
        home.never("Projetos/site/docker", NotAllowed);
        home.refused_when_taken("Projetos/site", "docker has .");
    }
    let home = Home::new();
    for name in ["config", "known_hosts", "authorized_keys", "id_ed25519.pub"] {
        home.file(&format!("Projetos/site/docker/.ssh/{name}"), "x");
    }
    home.free("Projetos/site");
    home.file("Projetos/site/docker/.bashrc", "x");
    home.refused_when_taken("Projetos/site", "docker has .ssh and .bashrc");
}

/// What a copy of a home has closed to this user may be a secret. By itself a closed folder is of many
/// projects, but for a `.ssh`.
#[test]
fn what_cannot_be_looked_at_counts_for_a_copy_of_a_home() {
    let home = Home::new();
    for (closed, mark) in [
        (".docker", ".docker/config.json"),
        (".claude", ".claude/.credentials.json"),
    ] {
        let project = format!("Projetos/site{closed}");
        let casa = format!("{project}/casa");
        home.dir(&format!("{casa}/{closed}"));
        home.mode(&format!("{casa}/{closed}"), 0o000);
        home.free(&project);
        // Chosen itself it is judged whole.
        assert_eq!(home.ground().fit(&casa).unwrap_err().problem, CannotWork);
        home.file(&format!("{casa}/.bashrc"), "x");
        home.refused_when_taken(&project, &format!("casa has {mark} and .bashrc"));
        home.mode(&format!("{casa}/{closed}"), 0o700);
    }
    home.dir("Projetos/dados/db");
    home.mode("Projetos/dados/db", 0o000);
    home.free("Projetos/dados");
    home.mode("Projetos/dados/db", 0o700);
    home.dir("Projetos/dados/casa/.ssh");
    home.free("Projetos/dados");
    home.mode("Projetos/dados/casa/.ssh", 0o000);
    home.refused_when_taken("Projetos/dados", "casa has .ssh");
    home.mode("Projetos/dados/casa/.ssh", 0o700);
}

/// Who has a folder already keeps it, whatever is in it by now: it may have written that itself.
#[test]
fn a_copy_of_a_home_is_looked_for_when_a_folder_is_taken() {
    let home = Home::new();
    home.file("Projetos/site/tests/fixtures/.netrc", "x");
    home.refused_when_taken("Projetos/site", "tests/fixtures has .netrc");
    home.file("Projetos/site/.netrc", "x");
    home.closed("Projetos/site", NotAllowed);
    let kept = home.ground().of_one_that_has_its_folder();
    kept.fit("Projetos/site").unwrap();
    // The rest is judged all the same.
    home.link(".config/x", &home.at("Projetos/site"));
    let kept = home.ground().of_one_that_has_its_folder();
    assert_eq!(kept.fit("Projetos/site").unwrap_err().problem, NotAllowed);
}

/// How far inside a folder a copy of a home is looked for, and what is beyond that.
#[test]
fn a_copy_of_a_home_is_looked_for_three_folders_down() {
    let home = Home::new();
    let found = "maio/casa has .netrc";
    home.file("Dados/Backups/2025/maio/casa/.netrc", "x");
    home.refused_when_taken("Dados/Backups", found);
    home.refused_when_taken("Dados/Backups/2025", found);
    home.file("Dados/Longe/a/b/c/casa/.netrc", "x");
    home.free("Dados/Longe");
    home.refused_when_taken("Dados/Longe/a", "b/c/casa has .netrc");
    // The nearer first: many folders deeper in do not hide one that is near.
    home.file("Dados/Cheia/z/.netrc", "x");
    for number in 0..COPY_FOLDERS {
        home.dir(&format!("Dados/Cheia/a/{number}/x"));
    }
    home.refused_when_taken("Dados/Cheia", "z has .netrc");
    // Two that a project has, and are no home's.
    home.dir("Projetos/site/.claude");
    home.dir("Projetos/site/.docker");
    home.repository("Projetos/site");
    home.file("Projetos/site/.git/x/.netrc", "x");
    home.free("Projetos/site");
}

/// A folder of thousands of files is looked through, and one of more than the bound is not.
#[test]
fn a_copy_of_a_home_is_looked_for_among_ten_thousand_entries() {
    let home = Home::new();
    home.file("Dados/fotos/casa/.netrc", "x");
    let more = |from: usize, to: usize| {
        for number in from..to {
            std::fs::write(home.at(&format!("Dados/fotos/{number}")), "").unwrap();
        }
    };
    more(0, 9_900);
    home.refused_when_taken("Dados/fotos", "casa has .netrc");
    more(9_900, COPY_ENTRIES + 1);
    home.free("Dados/fotos");
}

/// What a list costs is by what it shows, and not by what is in there.
#[test]
fn a_list_reads_no_folder_it_shows() {
    let home = Home::new();
    let read = |home: &Home| {
        let ground = home.ground();
        let before = READ.get();
        let until = Instant::now() + Duration::from_secs(60);
        ground.list(Some("Projetos"), None, until).unwrap().unwrap();
        READ.get() - before
    };
    let few = read(&home);
    for folder in 0..20 {
        home.dir(&format!("Projetos/cartazes/{folder}/a/b"));
    }
    home.file("Projetos/cartazes/3/casa/.netrc", "x");
    assert_eq!(read(&home), few);
    assert_eq!(few, 1, "the folder that was asked for");
    let before = READ.get();
    home.refused_when_taken("Projetos/cartazes", "3/casa has .netrc");
    assert!(
        READ.get() - before > 20,
        "the control: a look inside is counted"
    );
}

#[test]
fn never_a_folder_others_can_write_nor_anothers() {
    let home = Home::new();
    home.dir("Projetos/aberta");
    for mode in [0o770, 0o707, 0o1777, 0o720] {
        home.mode("Projetos/aberta", mode);
        home.never("Projetos/aberta", OthersCanWrite);
    }
    home.mode("Projetos/aberta", 0o755);
    home.free("Projetos/aberta");
    // The home itself.
    home.mode("", 0o775);
    assert_eq!(home.list(None).unwrap_err().problem, OthersCanWrite);
    home.mode("", 0o700);

    let mut stat = rustix::fs::stat(home.at("Projetos")).unwrap();
    closed_to_others(&stat).unwrap();
    stat.st_uid += 1;
    assert_eq!(closed_to_others(&stat).unwrap_err().problem, OthersCanWrite);
    // Every folder of `/` is root's.
    let plan = Plan {
        home: "/".into(),
        never: vec![],
        taken: vec![],
    };
    let roots = Ground::new(plan, &Ok(BTreeSet::new()));
    let roots = roots.unwrap();
    assert_eq!(roots.fit("usr/share").unwrap_err().problem, OthersCanWrite);
}

#[test]
fn never_a_link_wherever_it_leads() {
    let home = Home::new();
    std::fs::create_dir_all(home.root.join("disk")).unwrap();
    home.dir("Projetos/links/ao-lado/fontes");
    for (name, to) in [
        ("beside", "ao-lado".into()),
        ("inside", home.at("Projetos/cartazes")),
        ("out", home.root.join("disk")),
        ("up", home.home()),
        ("nowhere", home.at("nada")),
    ] {
        let path = format!("Projetos/links/{name}");
        home.link(&path, &to);
        assert_eq!(home.shown(&path), None, "{name} is listed");
        home.closed(&path, NotAllowed);
        home.closed(&format!("{path}/fontes"), NotAllowed);
    }
    // One that holds links is a project like any other.
    home.free("Projetos/links");
}

#[test]
fn never_a_bare_repository_nor_a_folder_inside_one() {
    let home = Home::new();
    home.dir("Projetos/repos/site.git");
    home.git("Projetos/repos/site.git", &["init", "-q", "--bare"]);
    home.never("Projetos/repos/site.git", NotAllowed);
    home.closed("Projetos/repos/site.git/hooks", NotAllowed);
    home.free("Projetos/repos");
}

#[test]
fn never_a_folder_whose_repository_is_not_an_ordinary_folders() {
    let mut home = Home::new();
    home.repository("Projetos/site");
    home.git("Projetos/site", &["worktree", "add", "-q", "../arvore"]);
    home.free("Projetos/site");
    home.free("Projetos/arvore");
    // The repository is a bot's.
    home.taken = vec![("bia".into(), home.at("Projetos/site"))];
    home.never("Projetos/arvore", NotAllowed);
    home.taken.clear();
    // It is in what no bot may have, in a hidden folder, outside the home, or bare.
    home.never = vec![("a login".into(), home.at("Projetos/site"))];
    home.never("Projetos/arvore", NotAllowed);
    home.never.clear();
    home.free("Projetos/arvore");
    for (from, bare) in [
        (".segredo/site", false),
        ("../fora/site", false),
        ("Projetos/b.git", true),
    ] {
        home.dir(from);
        match bare {
            false => home.repository(from),
            true => {
                let site = home.at("Projetos/site").display().to_string();
                home.git(from, &["clone", "-q", "--bare", &site, "."]);
            }
        }
        let tree = home.at("Projetos/outra").display().to_string();
        home.git(from, &["worktree", "add", "-q", "-b", "outra", &tree]);
        home.never("Projetos/outra", NotAllowed);
        std::fs::remove_dir_all(&tree).unwrap();
    }
}

/// Git follows a link where it reads the name of the common folder, and reads the index of the folder
/// the `.git` file names, whatever common folder that one says.
#[test]
fn never_a_folder_whose_repository_leads_out_by_its_own_files() {
    let home = Home::new();
    home.repository("Projetos/site");
    home.repository("../fora/site");
    let out = home.root.join("fora/site/.git");
    home.free("Projetos/site");
    home.file("../fora/names", out.to_str().unwrap());
    home.link(
        "Projetos/site/.git/commondir",
        &home.root.join("fora/names"),
    );
    home.never("Projetos/site", NotAllowed);
    std::fs::remove_file(home.at("Projetos/site/.git/commondir")).unwrap();
    home.free("Projetos/site");
    let own = home.at("Projetos/site/.git").display().to_string();
    home.file("../fora/tree/commondir", &own);
    let tree = home.root.join("fora/tree").display().to_string();
    home.file("Projetos/x/.git", &format!("gitdir: {tree}\n"));
    home.never("Projetos/x", NotAllowed);
}

#[test]
fn never_a_folder_whose_git_is_not_what_git_makes() {
    let home = Home::new();
    home.repository("Projetos/site");
    home.dir("Projetos/x");
    let site = home.at("Projetos/site/.git");
    home.link("Projetos/x/.git", &site);
    home.never("Projetos/x", NotAllowed);
    std::fs::remove_file(home.at("Projetos/x/.git")).unwrap();
    for text in [
        "",
        "gitdir: ",
        "gitdir: ../nada",
        "nothing",
        &"x".repeat(5000),
    ] {
        home.file("Projetos/x/.git", text);
        home.never("Projetos/x", NotAllowed);
    }
    std::fs::remove_file(home.at("Projetos/x/.git")).unwrap();
    // Its objects are another's.
    home.dir("Projetos/x/.git");
    home.link("Projetos/x/.git/objects", &site.join("objects"));
    home.never("Projetos/x", NotAllowed);
    std::fs::remove_dir_all(home.at("Projetos/x/.git")).unwrap();
    // Two that lead to each other.
    for (one, other) in [("x", "y"), ("y", "x")] {
        home.dir(&format!("Projetos/{one}/.git/objects"));
        let to = home.at(&format!("Projetos/{other}/.git"));
        home.file(
            &format!("Projetos/{one}/.git/commondir"),
            to.to_str().unwrap(),
        );
    }
    home.never("Projetos/x", NotAllowed);
}

/// A submodule's repository is in the one of the project that has it.
#[test]
fn a_submodule_is_as_ordinary_as_its_project() {
    let mut home = Home::new();
    home.repository("Projetos/parte");
    home.repository("Projetos/todo");
    let part = home.at("Projetos/parte").display().to_string();
    home.git(
        "Projetos/todo",
        &["submodule", "--quiet", "add", &part, "parte"],
    );
    home.free("Projetos/todo/parte");
    home.taken = vec![("bia".into(), home.at("Projetos/todo"))];
    home.closed("Projetos/todo/parte", TakenByBot);
}

#[test]
fn never_a_name_that_hides_what_it_says() {
    let home = Home::new();
    for name in [
        "a\u{202E}b",
        "a\u{200B}b",
        "a\u{2066}b",
        "a\u{AD}b",
        "a\u{A0}b",
        "\u{3164}",
        "a\nb",
        "a\u{1B}[8mb",
        " a",
        "a ",
    ] {
        home.never(&format!("Projetos/nomes/{name}"), NotAllowed);
    }
    let odd = home.at("Projetos/nomes").join(OsStr::from_bytes(b"a\xFFb"));
    std::fs::create_dir(odd).unwrap();
    assert_eq!(home.list(Some("Projetos/nomes")).unwrap().0, []);
    home.free("Projetos/nomes");
}

/// `é` as one letter and as two: the owner would see one name twice.
#[test]
fn never_the_one_of_two_names_that_reads_the_same() {
    let home = Home::new();
    home.dir("Projetos/n/e\u{301}");
    home.free("Projetos/n/e\u{301}");
    home.dir("Projetos/n/\u{e9}");
    home.free("Projetos/n/\u{e9}");
    home.never("Projetos/n/e\u{301}", NotAllowed);
}

/// On a disk that takes `GO` for `go`, one folder has both names. Here it changes its name.
#[test]
fn never_the_homes_folders_of_programs_by_another_name() {
    let home = Home::new();
    home.dir("go/src");
    let ground = home.ground();
    std::fs::rename(home.at("go"), home.at("GO")).unwrap();
    assert_eq!(ground.fit("GO/src").unwrap_err().problem, NotAllowed);
}

#[test]
fn never_files_nor_how_many() {
    let home = Home::new();
    home.file("Projetos/cartazes/a.txt", "x");
    let (folders, more) = home.list(Some("Projetos/cartazes")).unwrap();
    let names: Vec<_> = folders.into_iter().map(|folder| folder.name).collect();
    assert_eq!((names, more), (vec!["fontes".to_owned()], false));
    home.closed("Projetos/cartazes/a.txt", Missing);
    // Asked for a new folder where a file or a link is, it does not say that something is there.
    home.link("Projetos/cartazes/elo", Path::new("fontes"));
    for name in ["a.txt", "elo"] {
        let no = home.ground().room_at(&format!("Projetos/cartazes/{name}"));
        assert_eq!(no.unwrap_err().problem, NotAllowed, "{name}");
    }
}

/// The table's rows in one home, and the lists a phone gets of it.
#[test]
fn a_home_with_all_of_them_shows_only_what_is_ordinary() {
    let mut home = Home::new();
    for path in [
        ".ssh",
        ".claude",
        "bin",
        "go",
        "snap",
        "flutter/bin",
        "Contas/claude",
    ] {
        home.dir(path);
    }
    home.dir("Copia/.gnupg");
    home.dir("Aberta");
    home.mode("Aberta", 0o777);
    home.dir("b.git");
    home.git("b.git", &["init", "-q", "--bare"]);
    home.link("Disco", &home.root);
    home.file("dotfiles/zshrc", "x");
    home.link(".zshrc", Path::new("dotfiles/zshrc"));
    home.dir("oculto\u{200B}");
    home.file("lista.txt", "x");
    home.repository("Projetos/site");
    home.dir("Projetos/bia");
    home.never = vec![
        ("programs".into(), home.at("flutter")),
        ("a login".into(), home.at("Contas/claude")),
    ];
    home.taken = vec![("bia".into(), home.at("Projetos/bia"))];
    let shown = |path| -> Vec<(String, FolderIs, bool)> {
        let (folders, _) = home.list(path).unwrap();
        folders.into_iter().map(|f| (f.name, f.is, f.git)).collect()
    };
    let open = FolderIs::OpenOnly;
    assert_eq!(
        shown(None),
        [
            ("FoldBots".to_owned(), open.clone(), false),
            ("Contas".to_owned(), open, false),
            ("Projetos".to_owned(), FolderIs::HoldsBot, false),
        ]
    );
    let bia = FolderIs::TakenByBot { bot: "bia".into() };
    assert_eq!(
        shown(Some("Projetos")),
        [
            ("bia".to_owned(), bia, false),
            ("cartazes".to_owned(), FolderIs::Free, false),
            ("site".to_owned(), FolderIs::Free, true),
        ]
    );
    assert_eq!(shown(Some("Contas")), []);
}

// Lists.

#[test]
fn foldbots_comes_first_once_there_or_not() {
    let home = Home::new();
    home.dir("Arquivos");
    let names = |home: &Home| -> Vec<String> {
        let (folders, _) = home.list(None).unwrap();
        folders.into_iter().map(|folder| folder.name).collect()
    };
    let all = ["FoldBots", "Arquivos", "Projetos"];
    assert_eq!(names(&home), all);
    assert_eq!(home.list(Some("FoldBots")).unwrap(), (vec![], false));
    home.dir("FoldBots/convites");
    assert_eq!(names(&home), all);
    home.free("FoldBots/convites");
    // Elsewhere it is a name like any other.
    home.dir("Projetos/FoldBots");
    assert_eq!(home.shown("Projetos/FoldBots"), Some(FolderIs::Free));
}

#[test]
fn the_pages_of_a_list_follow_one_another() {
    let home = Home::new();
    for number in 0..200 {
        home.dir(&format!("Muitas/pasta {number:03}"));
        home.dir(&format!("Pasta {number:03}"));
    }
    for (path, first, all) in [(Some("Muitas"), "pasta 000", 200), (None, "FoldBots", 203)] {
        let until = Instant::now() + Duration::from_secs(60);
        let (mut names, mut after): (Vec<String>, Option<String>) = (Vec::new(), None);
        loop {
            let page = home.ground().list(path, after.as_deref(), until);
            let (folders, more) = page.unwrap().unwrap();
            assert!(folders.len() == FOLDERS_MAX || !more);
            names.extend(folders.into_iter().map(|folder| folder.name));
            after = names.last().cloned();
            if !more {
                break;
            }
        }
        let once: BTreeSet<_> = names.iter().collect();
        assert_eq!((names.len(), once.len()), (all, all));
        assert_eq!(names[0], first);
    }
    // After the last one of a page alone.
    let until = Instant::now() + Duration::from_secs(60);
    let rest = home.ground().list(None, Some("FoldBots"), until).unwrap();
    assert_eq!(rest.unwrap().0[0].name, "Muitas");
    // Out of time.
    let page = home.ground().list(None, None, Instant::now());
    assert_eq!(page.unwrap(), None);
}

// What moves while it is looked at.

/// Each folder is judged as it was opened, not as its path says a moment later.
#[test]
fn a_folder_swapped_for_a_link_on_the_way_is_never_followed() {
    let home = Home::new();
    home.dir("Projetos/troca/dentro");
    home.dir("Projetos/.segredo/dentro");
    let ground = home.ground();
    /// Ends the thread that swaps, also when an assertion fails.
    struct Done<'a>(&'a AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let done = AtomicBool::new(false);
    let secret = id_of(&home.at("Projetos/.segredo/dentro")).unwrap();
    let mut fine = 0;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            // Nothing on the way of this one leaves the folder it is in.
            home.link("Projetos/elo", Path::new(".segredo"));
            let swap = |a: &str, b: &str| {
                rustix::fs::renameat_with(
                    CWD,
                    home.at(a),
                    CWD,
                    home.at(b),
                    rustix::fs::RenameFlags::EXCHANGE,
                )
                .unwrap();
            };
            while !done.load(Ordering::Relaxed) {
                swap("Projetos/troca", "Projetos/elo");
            }
        });
        let _done = Done(&done);
        for _ in 0..20_000 {
            match ground.fit("Projetos/troca/dentro") {
                Ok(fit) => {
                    fine += 1;
                    assert_ne!(fit.id, secret, "it went through the link");
                }
                Err(no) => assert_eq!(no.problem, NotAllowed, "{}", no.why),
            }
        }
    });
    assert!(fine > 0, "the folder itself was never seen");
}

#[test]
fn what_is_opened_is_judged_by_its_own_mode() {
    let home = Home::new();
    let ground = home.ground();
    let at = ground.walk("Projetos").unwrap();
    // Another folder takes its place after it was opened.
    std::fs::rename(home.at("Projetos"), home.at("Antes")).unwrap();
    home.dir("Projetos/cartazes/outra");
    home.mode("Projetos/cartazes", 0o777);
    let inside = ground.enter(&at, "cartazes", REPOSITORIES).unwrap();
    assert_eq!(inside.id, id_of(&home.at("Antes/cartazes")).unwrap());
    assert_eq!(
        ground.fit("Projetos/cartazes").unwrap_err().problem,
        OthersCanWrite
    );
}

// New folders.

#[test]
fn a_new_folder_is_named_after_the_function() {
    for (name, slug) in [
        ("Convites", "convites"),
        ("Cartazes & Ação do Mês!", "cartazes-acao-do-mes"),
        ("  --a--  ", "a"),
        ("../.ssh", "ssh"),
        ("", "bot"),
        ("🙂 !", "bot"),
        ("\u{3164}", "bot"),
        ("İnci", "inci"),
        ("한국", "한국"),
        ("Straße 9", "straße-9"),
    ] {
        assert_eq!(super::slug(name), slug, "{name:?}");
    }
    let long = super::slug(&"é𝔸".repeat(100));
    assert!(long.len() <= FRESH_MAX && check(&long).is_ok(), "{long}");
}

#[test]
fn a_new_folder_is_the_owners_alone_and_counted_when_there_is_one() {
    let home = Home::new();
    let ground = home.ground();
    for path in [
        "FoldBots/convites",
        "FoldBots/convites-2",
        "FoldBots/convites-3",
    ] {
        assert_eq!(ground.fresh("Convites").unwrap(), path);
        ground.make(path).unwrap();
        assert_eq!(
            home.at(path).metadata().unwrap().permissions().mode() & 0o777,
            0o700
        );
        home.free(path);
    }
    // What is there may be a file, or a bot's whose folder is gone.
    home.file("FoldBots/lista", "x");
    assert_eq!(ground.fresh("lista").unwrap(), "FoldBots/lista-2");
    let mut home = home;
    home.taken = vec![("bia".into(), home.at("FoldBots/festa"))];
    assert_eq!(home.ground().fresh("festa").unwrap(), "FoldBots/festa-2");
}

/// So a question asked again after its answer was lost finds the bot it made.
#[test]
fn a_choice_asked_again_is_the_same_folder() {
    let fresh = |name: &str| Choice::Fresh { name: name.into() };
    let (make, used) = (
        Choice::Make { path: "a/b".into() },
        Choice::Use { path: "a/b".into() },
    );
    for (choice, path, made, same) in [
        (&fresh("Convites"), "FoldBots/convites", true, true),
        (&fresh("Convites"), "FoldBots/convites-12", true, true),
        (&fresh("Convites"), "FoldBots/convites", false, false),
        (&fresh("Convites"), "FoldBots/convites-de-ano", true, false),
        (&fresh("Convites"), "FoldBots/convite", true, false),
        (&fresh("Convites"), "Projetos/convites", true, false),
        (&make, "a/b", true, true),
        (&make, "a/b", false, false),
        (&used, "a/b", false, true),
        (&used, "a/b", true, false),
        (&used, "a/c", false, false),
    ] {
        assert_eq!(
            Ground::is_for(choice, path, made),
            same,
            "{choice:?} {path}"
        );
    }
}

#[test]
fn a_new_folder_where_there_is_one_is_refused() {
    let home = Home::new();
    let ground = home.ground();
    home.file("Projetos/lista", "x");
    for (path, problem) in [
        ("Projetos/cartazes", Exists),
        ("Projetos/lista", NotAllowed),
        ("Projetos/nada/nova", Missing),
        ("Projetos/.nova", NotAllowed),
        ("Nova", TopFolder),
    ] {
        assert_eq!(ground.room_at(path).unwrap_err().problem, problem, "{path}");
    }
    let long = format!("Projetos/{}", "é".repeat(200));
    assert_eq!(ground.room_at(&long).unwrap_err().problem, CannotWork);
    let new = ground.room_at("Projetos/nova").unwrap();
    assert_eq!(new, home.at("Projetos/nova"));
    // Someone made one meanwhile.
    home.dir("Projetos/nova");
    assert_eq!(ground.make("Projetos/nova").unwrap_err().problem, Exists);
}

#[test]
fn foldbots_that_will_not_do_gives_no_new_folder() {
    let home = Home::new();
    home.link("FoldBots", &home.at("Projetos/cartazes"));
    assert_eq!(home.ground().fresh("x").unwrap_err().problem, NotAllowed);
    let first = &home.list(None).unwrap().0[0];
    assert_eq!(
        (first.name.as_str(), &first.is),
        ("FoldBots", &FolderIs::OpenOnly)
    );
    assert_eq!(home.at("Projetos/cartazes").read_dir().unwrap().count(), 1);
}

#[test]
fn only_an_empty_folder_is_removed() {
    let home = Home::new();
    let ground = home.ground();
    home.file("Projetos/cheia/a.txt", "x");
    assert!(!ground.remove("Projetos/cheia"));
    assert!(home.at("Projetos/cheia/a.txt").exists());
    home.dir("Projetos/com pasta/x");
    assert!(!ground.remove("Projetos/com pasta"));
    home.dir("Projetos/vazia");
    assert!(ground.remove("Projetos/vazia"));
    assert!(!home.at("Projetos/vazia").exists());
    assert!(ground.remove("Projetos/vazia"), "gone is gone");
    // Never through a link, and never the link.
    home.dir("Projetos/real/vazia");
    home.link("Projetos/elo", &home.at("Projetos/real"));
    assert!(!ground.remove("Projetos/elo/vazia"));
    home.link("Projetos/elo2", &home.at("Projetos/real/vazia"));
    assert!(!ground.remove("Projetos/elo2"));
    assert!(home.at("Projetos/real/vazia").exists());
    for path in ["Projetos", "", "..", "Projetos/../x"] {
        assert!(!ground.remove(path), "{path}");
    }
}

/// Needs a temporary folder on btrfs: `TMPDIR=/var/tmp cargo test -p service subvolume -- --ignored`.
#[test]
#[ignore = "needs a temporary folder on btrfs"]
fn a_subvolume_is_a_folder_and_no_mount() {
    let home = Home::new();
    let made = Command::new("btrfs")
        .args(["subvolume", "create"])
        .arg(home.at("Projetos/sub"))
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    home.free("Projetos/sub");
    home.dir("Projetos/sub/dentro");
    home.free("Projetos/sub/dentro");
    std::fs::remove_dir(home.at("Projetos/sub/dentro")).unwrap();
    assert!(home.ground().remove("Projetos/sub"));
}
