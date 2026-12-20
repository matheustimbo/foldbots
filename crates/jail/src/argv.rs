//! A [`Jail`] as bubblewrap's argument list.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

use crate::spec::Jail;
use crate::system::SystemMount;

#[derive(Default)]
struct Args(Vec<OsString>);

impl Args {
    fn flags(&mut self, flags: &[&str]) {
        self.0.extend(flags.iter().map(OsString::from));
    }

    fn op<const N: usize, V: AsRef<OsStr>>(&mut self, flag: &str, values: [V; N]) {
        self.0.push(flag.into());
        self.0.extend(values.iter().map(|v| v.as_ref().to_owned()));
    }
}

/// The host name inside the jail, so the host's own name does not leak.
pub const HOSTNAME: &str = "jail";

impl Jail {
    /// Bubblewrap's arguments for this jail, without the program name `bwrap` itself.
    ///
    /// Namespaces: a new user namespace that cannot make another, and new PID, IPC, network,
    /// UTS and cgroup namespaces. None is optional: if the kernel refuses one, bubblewrap fails.
    /// Then the environment, the system read-only, a fresh `/proc` and `/dev` and a private
    /// `/tmp`, then the named paths. The order matters where paths meet: the tmpfs on `/tmp` comes
    /// before any named path below it.
    pub fn args(&self) -> Vec<OsString> {
        let spec = &self.spec;
        let mut args = Args::default();
        args.flags(&[
            "--unshare-user",
            "--disable-userns",
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-net",
            "--unshare-uts",
            "--unshare-cgroup",
        ]);
        args.op("--hostname", [HOSTNAME]);
        args.flags(&["--die-with-parent", "--new-session"]);
        args.op("--cap-drop", ["ALL"]);
        args.flags(&["--clearenv"]);
        for (name, value) in &spec.env {
            args.op("--setenv", [OsStr::new(name), value]);
        }
        for mount in &self.system {
            match mount {
                SystemMount::Folder(path) => args.op("--ro-bind", [path, path]),
                SystemMount::Link { path, target } => {
                    args.op("--symlink", [target.as_os_str(), OsStr::new(path)]);
                }
            }
        }
        args.op("--proc", ["/proc"]);
        args.op("--dev", ["/dev"]);
        args.op("--tmpfs", ["/tmp"]);
        for path in &spec.read_only {
            args.op("--ro-bind", [&path.source, &path.inside]);
        }
        let project = &spec.project;
        args.op("--bind", [project.source.path(), &project.inside]);
        args.op("--bind", [&spec.state, &spec.state]);
        args.op("--ro-bind", [&spec.socket_dir, &spec.socket_dir]);
        args.op("--chdir", [&project.inside]);
        args.0.push("--".into());
        args.0.push(spec.program.clone().into());
        args.0.extend(spec.args.iter().cloned());
        args.0
    }

    /// A command that runs `bwrap` with [`Jail::args`] and an empty environment of its own.
    pub fn command(&self, bwrap: &Path) -> Command {
        let mut command = Command::new(bwrap);
        command.args(self.args()).env_clear();
        command
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    use super::HOSTNAME;
    use crate::spec::{Jail, Project, ProjectSource, ReadOnlyAt, Spec};
    use crate::system::SYSTEM;
    use crate::test_support::Scratch;

    /// One bubblewrap option and its values.
    #[derive(Debug, PartialEq)]
    struct Op {
        flag: String,
        values: Vec<OsString>,
    }

    /// The argument list read back as options, plus the command after `--`. Every flag the jail
    /// may emit is in this table, so a new one fails here until a test covers it.
    fn parse(args: &[OsString]) -> (Vec<Op>, Vec<OsString>) {
        let arity = |flag: &str| match flag {
            "--unshare-user" | "--disable-userns" | "--unshare-pid" | "--unshare-ipc"
            | "--unshare-net" | "--unshare-uts" | "--unshare-cgroup" | "--die-with-parent"
            | "--new-session" | "--clearenv" => 0,
            "--hostname" | "--proc" | "--dev" | "--tmpfs" | "--chdir" | "--cap-drop" => 1,
            "--setenv" | "--bind" | "--ro-bind" | "--symlink" => 2,
            other => panic!("the jail emitted {other}, which no test knows"),
        };
        let mut ops = Vec::new();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            let flag = arg.to_str().expect("flags are UTF-8");
            if flag == "--" {
                return (ops, rest.cloned().collect());
            }
            let values = (0..arity(flag))
                .map(|_| rest.next().expect("a flag's value").clone())
                .collect();
            ops.push(Op {
                flag: flag.to_owned(),
                values,
            });
        }
        panic!("no `--` before the command");
    }

    struct Fixture {
        scratch: Scratch,
        spec: Spec,
    }

    fn fixture() -> Fixture {
        let scratch = Scratch::new();
        let dirs = ["home", "project", "state", "exit", "tools"].map(|d| scratch.dir(d));
        let tool = scratch.file("tools/helper");
        let spec = Spec {
            project: Project {
                inside: dirs[1].clone(),
                source: ProjectSource::Folder(dirs[1].clone()),
            },
            state: dirs[2].clone(),
            socket_dir: dirs[3].clone(),
            read_only: vec![tool.into()],
            env: vec![
                ("HOME".into(), dirs[2].clone().into()),
                ("PATH".into(), "/usr/bin".into()),
            ],
            program: "/usr/bin/provider".into(),
            args: vec!["--bind".into(), "/".into(), "x y".into()],
        };
        Fixture { scratch, spec }
    }

    fn jail(fixture: &Fixture) -> Jail {
        Jail::new(fixture.spec.clone(), &fixture.scratch.path("home")).expect("a valid spec")
    }

    fn ops(fixture: &Fixture) -> Vec<Op> {
        parse(&jail(fixture).args()).0
    }

    fn has(ops: &[Op], flag: &str, values: &[&OsStr]) -> bool {
        ops.iter().any(|op| {
            op.flag == flag
                && op
                    .values
                    .iter()
                    .map(OsString::as_os_str)
                    .eq(values.iter().copied())
        })
    }

    fn index(ops: &[Op], flag: &str, values: &[&OsStr]) -> usize {
        ops.iter()
            .position(|op| {
                op.flag == flag
                    && op
                        .values
                        .iter()
                        .map(OsString::as_os_str)
                        .eq(values.iter().copied())
            })
            .unwrap_or_else(|| panic!("no {flag} {values:?}"))
    }

    fn os(path: &Path) -> &OsStr {
        path.as_os_str()
    }

    #[test]
    fn every_namespace_is_new_and_none_is_optional() {
        let ops = ops(&fixture());
        for flag in [
            "--unshare-user",
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-net",
            "--unshare-uts",
            "--unshare-cgroup",
        ] {
            assert!(has(&ops, flag, &[]), "missing {flag}");
        }
    }

    #[test]
    fn the_jail_cannot_make_a_user_namespace() {
        assert!(has(&ops(&fixture()), "--disable-userns", &[]));
    }

    #[test]
    fn the_jail_dies_with_its_parent_in_a_session_of_its_own() {
        let ops = ops(&fixture());
        assert!(has(&ops, "--die-with-parent", &[]));
        assert!(has(&ops, "--new-session", &[]));
        assert!(has(&ops, "--cap-drop", &[OsStr::new("ALL")]));
    }

    #[test]
    fn the_host_name_is_the_jails_own() {
        assert!(has(&ops(&fixture()), "--hostname", &[OsStr::new(HOSTNAME)]));
    }

    #[test]
    fn proc_dev_and_tmp_are_fresh() {
        let ops = ops(&fixture());
        assert!(has(&ops, "--proc", &[OsStr::new("/proc")]));
        assert!(has(&ops, "--dev", &[OsStr::new("/dev")]));
        assert!(has(&ops, "--tmpfs", &[OsStr::new("/tmp")]));
    }

    /// What the host has at each system path: a folder, a symlink and its target, or nothing.
    fn host_system() -> Vec<(&'static str, Option<PathBuf>)> {
        SYSTEM
            .iter()
            .filter_map(|path| {
                let meta = std::fs::symlink_metadata(path).ok()?;
                let link = meta
                    .file_type()
                    .is_symlink()
                    .then(|| std::fs::read_link(path).expect("a symlink's target"));
                Some((*path, link))
            })
            .collect()
    }

    #[test]
    fn the_system_folders_are_read_only_and_its_symlinks_into_usr_stay_symlinks() {
        let ops = ops(&fixture());
        let mut links = 0;
        for (path, link) in host_system() {
            let path = OsStr::new(path);
            match link {
                Some(target) => {
                    links += 1;
                    assert!(
                        has(&ops, "--symlink", &[target.as_os_str(), path]),
                        "{path:?} should be the symlink {target:?}"
                    );
                    assert!(
                        !ops.iter()
                            .any(|op| op.flag.contains("bind") && op.values[1] == path),
                        "{path:?} is bound as a folder"
                    );
                }
                None => assert!(has(&ops, "--ro-bind", &[path, path]), "missing {path:?}"),
            }
        }
        // Every Linux host this crate runs on has merged `/usr`: `/bin` and `/lib` are symlinks.
        assert!(links >= 2, "no system symlink on this host to test");
    }

    #[test]
    fn the_project_and_state_are_writable_and_the_socket_folder_is_not() {
        let fixture = fixture();
        let ops = ops(&fixture);
        let project = fixture.scratch.path("project");
        let state = fixture.scratch.path("state");
        let exit = fixture.scratch.path("exit");
        assert!(has(&ops, "--bind", &[os(&project), os(&project)]));
        assert!(has(&ops, "--bind", &[os(&state), os(&state)]));
        assert!(has(&ops, "--ro-bind", &[os(&exit), os(&exit)]));
        assert!(has(
            &ops,
            "--ro-bind",
            &[os(&fixture.scratch.path("tools/helper")); 2]
        ));
    }

    #[test]
    fn a_read_only_path_is_bound_from_its_source_at_its_inside_path() {
        let mut fixture = fixture();
        let tools = fixture.scratch.path("tools");
        fixture.spec.read_only = vec![ReadOnlyAt {
            source: tools.clone(),
            inside: "/opt/tools".into(),
        }];
        let ops = ops(&fixture);
        assert!(has(
            &ops,
            "--ro-bind",
            &[os(&tools), OsStr::new("/opt/tools")]
        ));
    }

    #[test]
    fn the_project_comes_from_its_source() {
        let mut fixture = fixture();
        let source = fixture.scratch.dir("view");
        let inside = PathBuf::from("/srv/project");
        fixture.spec.project = Project {
            inside: inside.clone(),
            source: ProjectSource::Folder(source.clone()),
        };
        let ops = ops(&fixture);
        assert!(has(&ops, "--bind", &[os(&source), os(&inside)]));
        assert!(has(&ops, "--chdir", &[os(&inside)]));
    }

    #[test]
    fn nothing_is_bound_but_the_system_and_what_the_spec_names() {
        let fixture = fixture();
        let ops = ops(&fixture);
        let mut bound: Vec<PathBuf> = ops
            .iter()
            .filter(|op| op.flag.contains("bind"))
            .map(|op| PathBuf::from(&op.values[1]))
            .collect();
        bound.sort();
        let mut expected: Vec<PathBuf> = host_system()
            .into_iter()
            .filter(|(_, link)| link.is_none())
            .map(|(path, _)| PathBuf::from(path))
            .collect();
        expected
            .extend(["project", "state", "exit", "tools/helper"].map(|p| fixture.scratch.path(p)));
        expected.sort();
        assert_eq!(bound, expected);
        let mounts: Vec<&Op> = ops
            .iter()
            .filter(|op| matches!(op.flag.as_str(), "--proc" | "--dev" | "--tmpfs"))
            .collect();
        assert_eq!(mounts.len(), 3, "{mounts:?}");
    }

    #[test]
    fn the_tmpfs_comes_before_any_bind_below_tmp() {
        let fixture = fixture();
        let ops = ops(&fixture);
        let tmpfs = index(&ops, "--tmpfs", &[OsStr::new("/tmp")]);
        let first_bind = ops
            .iter()
            .position(|op| op.flag.contains("bind") && !SYSTEM.iter().any(|s| op.values[1] == **s));
        assert!(first_bind.is_some_and(|bind| bind > tmpfs), "{ops:?}");
    }

    #[test]
    fn the_environment_holds_only_the_named_variables() {
        let fixture = fixture();
        let ops = ops(&fixture);
        let clear = index(&ops, "--clearenv", &[]);
        let set: Vec<(usize, &Op)> = ops
            .iter()
            .enumerate()
            .filter(|(_, op)| op.flag == "--setenv")
            .collect();
        assert!(
            set.iter().all(|(i, _)| *i > clear),
            "a variable set before --clearenv is lost"
        );
        let set: Vec<&[OsString]> = set.iter().map(|(_, op)| op.values.as_slice()).collect();
        let expected: Vec<[OsString; 2]> = fixture
            .spec
            .env
            .iter()
            .map(|(k, v)| [OsString::from(k), v.clone()])
            .collect();
        assert_eq!(
            set,
            expected.iter().map(|e| e.as_slice()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_command_runs_in_the_project_after_the_options() {
        let fixture = fixture();
        let (ops, command) = parse(&jail(&fixture).args());
        assert!(has(
            &ops,
            "--chdir",
            &[os(&fixture.scratch.path("project"))]
        ));
        let expected: Vec<OsString> = ["/usr/bin/provider", "--bind", "/", "x y"]
            .map(OsString::from)
            .into();
        assert_eq!(
            command, expected,
            "arguments that look like flags stay the program's"
        );
    }

    #[test]
    fn the_command_is_bwrap_with_the_args() {
        let fixture = fixture();
        let jail = jail(&fixture);
        let command = jail.command(Path::new("/usr/bin/bwrap"));
        assert_eq!(command.get_program(), "/usr/bin/bwrap");
        assert!(
            command
                .get_args()
                .eq(jail.args().iter().map(OsString::as_os_str))
        );
    }
}
