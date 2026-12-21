//! The commands of a lexed line, read for the files they name. A command resolves only in a
//! form listed here; any other form makes the line unresolved, and a command that leaves the
//! shell's state unknown (its folder, its search path, its functions) ends the reading there.
//!
//! - `NAME=value` before a command, `export`, `readonly` and `local` with `NAME=value` or
//!   `NAME` words, quoted or not, and `env`'s `NAME=value` words: each part of the value
//!   between `:` or blanks names a path; an empty part of `PATH` is the current folder, and
//!   unresolved.
//! - The wrappers `env`, `exec`, `command`, `nohup`, `nice`, `time`, and `timeout DURATION`,
//!   with no option: the command after them is read in their place.
//! - `cd` to the project root alone; `.` and `source` with one plain path, read as a hook file
//!   reads it.
//! - The builtins in [`DATA`], whose arguments are data.
//! - The programs in [`INTERPRETERS`] as `PROGRAM FILE [ARGS]`, and the shells `sh`, `bash` and
//!   `dash` also as `SHELL -c LINE [ARGS]`, whose line is read in turn; any option, or no file,
//!   is unresolved. The build tools and code-taking programs in [`CODE`] are unresolved, and
//!   `make` protects its makefiles first.
//! - `git` with `-c key[=value]` options only, each setting read as the owner's config would be;
//!   the subcommand's own arguments are read as any program's.
//! - Any other program, by the base name of its word: the word names a file unless it is
//!   absolute, and so does each argument: a plain word, the value of `--option=value`, and a
//!   `name=value` word and its value. A short option with a `/` or `.` after its dash is
//!   unresolved.
//!
//! The other builtins of bash 5.3 (`compgen -b`), `xargs`, `find` with `-exec`, `-execdir`, `-ok`
//! or `-okdir`, and the reserved words `case for select function coproc [[ ]]` are unresolved.

use std::ops::ControlFlow;

use super::{Context, Found, MARK, Named, Nested, Role, Token, Word, named};

type Flow = ControlFlow<()>;

/// Reserved words that may come before a command and change nothing it names.
const RESERVED: [&str; 12] = [
    "if", "then", "elif", "else", "fi", "while", "until", "do", "done", "!", "{", "}",
];

/// Reserved words the reader does not model.
const REFUSED_RESERVED: [&str; 7] = ["case", "esac", "for", "select", "in", "function", "coproc"];

/// Builtins whose arguments are data: what they print, a status, a count, what `test`
/// compares (a file `test` only looks at runs no program).
const DATA: [&str; 17] = [
    ":", "true", "false", "echo", "printf", "exit", "return", "shift", "set", "test", "[", "read",
    "wait", "break", "continue", "umask", "pwd",
];

/// Every builtin of bash 5.3, as `compgen -b` lists them on the machine this was written on:
/// one not modeled here is unresolved.
const BUILTINS: [&str; 61] = [
    ".",
    ":",
    "[",
    "alias",
    "bg",
    "bind",
    "break",
    "builtin",
    "caller",
    "cd",
    "command",
    "compgen",
    "complete",
    "compopt",
    "continue",
    "declare",
    "dirs",
    "disown",
    "echo",
    "enable",
    "eval",
    "exec",
    "exit",
    "export",
    "false",
    "fc",
    "fg",
    "getopts",
    "hash",
    "help",
    "history",
    "jobs",
    "kill",
    "let",
    "local",
    "logout",
    "mapfile",
    "popd",
    "printf",
    "pushd",
    "pwd",
    "read",
    "readarray",
    "readonly",
    "return",
    "set",
    "shift",
    "shopt",
    "source",
    "suspend",
    "test",
    "times",
    "trap",
    "true",
    "type",
    "typeset",
    "ulimit",
    "umask",
    "unalias",
    "unset",
    "wait",
];

/// Programs that run a file of code given as their first argument.
const INTERPRETERS: [&str; 17] = [
    "sh", "bash", "dash", "ksh", "mksh", "zsh", "ash", "python", "pypy", "node", "nodejs", "perl",
    "ruby", "php", "lua", "luajit", "tclsh",
];

/// The shells whose `-c` line is read as this module reads one.
const SHELLS: [&str; 3] = ["sh", "bash", "dash"];

/// Programs that take code inline, from a module, from a project file the reader does not
/// follow, or by a name they resolve themselves.
const CODE: [&str; 24] = [
    "awk", "gawk", "mawk", "nawk", "sed", "gsed", "make", "gmake", "npx", "npm", "pnpm", "pnpx",
    "yarn", "bun", "bunx", "deno", "tsx", "ts-node", "cargo", "go", "rake", "just", "xargs",
    "busybox",
];

const MAKEFILES: [&str; 3] = ["GNUmakefile", "makefile", "Makefile"];

pub(super) fn classify(tokens: &[Token], cx: &Context, found: &mut Found) {
    let mut words: Vec<&Word> = Vec::new();
    let mut first = true;
    let mut tokens = tokens.iter();
    while let Some(token) = tokens.next() {
        let target = match token {
            Token::Word(word) => {
                words.push(word);
                continue;
            }
            Token::Control => {
                // A command the reader does not model leaves the value unresolved; what follows
                // is still read, since each path it names is protected for more, never less.
                let _ = command(&words, cx, found, std::mem::replace(&mut first, false));
                words.clear();
                continue;
            }
            Token::ToFile | Token::ToDescriptor => match tokens.next() {
                Some(Token::Word(target)) => target,
                _ => return found.unresolved("a redirection with no file"),
            },
        };
        let descriptor = matches!(token, Token::ToDescriptor);
        let number = target.text == "-" || target.text.chars().all(|c| c.is_ascii_digit());
        match (descriptor, target.plain()) {
            (true, _) if number && !target.quoted && !target.text.is_empty() => {}
            (false, true) => push(found, cx, &target.text, Role::Plain),
            _ => found.unresolved("a redirection the reader does not model"),
        }
    }
    let _ = command(&words, cx, found, first);
}

fn stop(found: &mut Found, reason: &str) -> Flow {
    found.unresolved(reason);
    ControlFlow::Break(())
}

/// One simple command: its reserved words, its assignments, then what it runs.
fn command(words: &[&Word], cx: &Context, found: &mut Found, first: bool) -> Flow {
    let mut rest = words;
    while let [word, tail @ ..] = rest {
        let reserved = !word.quoted && !word.data && word.unknown.is_none();
        if reserved && REFUSED_RESERVED.contains(&word.text.as_str()) {
            return stop(found, "a reserved word the reader does not model");
        }
        if !(reserved && RESERVED.contains(&word.text.as_str())) {
            break;
        }
        rest = tail;
    }
    while let [word, tail @ ..] = rest {
        let Some(at) = word.assignment else { break };
        assign(found, cx, word, at);
        rest = tail;
    }
    run(rest, cx, found, first && !cx.program_is_named)
}

/// A command's words, from its program on. `named_program`: the program is no file.
fn run(words: &[&Word], cx: &Context, found: &mut Found, named_program: bool) -> Flow {
    let Some((program, args)) = words.split_first() else {
        return ControlFlow::Continue(());
    };
    for arg in args {
        if let Some(reason) = &arg.unknown {
            found.unresolved(reason.clone());
        }
    }
    if let Some(reason) = &program.unknown {
        return stop(found, reason);
    }
    let text = program.text.as_str();
    let reserved = RESERVED.contains(&text) || REFUSED_RESERVED.contains(&text);
    if !program.plain() || program.assignment.is_some() || reserved && !program.quoted {
        return stop(found, "a command whose name is not known");
    }
    if named_program {
        return any_program(found, cx, args);
    }
    if !text.contains('/') && (BUILTINS.contains(&text) || text == "time") {
        return builtin(text, args, cx, found);
    }
    push(found, cx, text, Role::Plain);
    let base = text.rsplit('/').next().unwrap_or(text);
    program_named(base, args, cx, found)
}

fn builtin(name: &str, args: &[&Word], cx: &Context, found: &mut Found) -> Flow {
    match name {
        "exec" | "command" | "time" => match args.first() {
            Some(option) if option.text.starts_with('-') => {
                stop(found, "a wrapper with an option the reader does not model")
            }
            _ => run(args, cx, found, false),
        },
        "cd" => match args {
            [dir] if dir.plain() && cx.root.join(&dir.text) == cx.root => ControlFlow::Continue(()),
            _ => stop(found, "a cd to anywhere but the project root"),
        },
        "." | "source" => match args {
            [file] if file.plain() => {
                push(found, cx, &file.text, Role::Sourced);
                ControlFlow::Continue(())
            }
            _ => stop(found, "a . or source with anything but one plain path"),
        },
        "export" | "readonly" | "local" => {
            for word in args {
                let name = word.text.split('=').next().unwrap_or_default();
                if word.text.starts_with('-') || !super::is_name(name) {
                    return stop(found, "an export the reader does not model");
                }
                if word.text.contains('=') {
                    assign(found, cx, word, name.len() + 1);
                }
            }
            ControlFlow::Continue(())
        }
        _ if DATA.contains(&name) => {
            if args.iter().any(|a| a.path_var || a.brace) {
                found.unresolved("$PATH or a brace outside an assignment");
            }
            ControlFlow::Continue(())
        }
        _ => stop(found, "a builtin the reader does not model"),
    }
}

/// A program's arguments, by the program's base name.
fn program_named(base: &str, args: &[&Word], cx: &Context, found: &mut Found) -> Flow {
    match base {
        "env" => {
            let mut rest = args;
            while let [word, tail @ ..] = rest {
                if word.text.starts_with('-') {
                    return stop(found, "an env option the reader does not model");
                }
                let name = word.text.split('=').next().unwrap_or_default();
                if !(word.text.contains('=') && super::is_name(name)) {
                    break;
                }
                assign(found, cx, word, name.len() + 1);
                rest = tail;
            }
            run(rest, cx, found, false)
        }
        "nohup" | "nice" => match args.first() {
            Some(option) if option.text.starts_with('-') => {
                stop(found, "a wrapper with an option the reader does not model")
            }
            _ => run(args, cx, found, false),
        },
        "timeout" => match args {
            [duration, rest @ ..] if duration.plain() && is_duration(&duration.text) => {
                run(rest, cx, found, false)
            }
            _ => stop(found, "a timeout the reader does not model"),
        },
        "git" => git(args, cx, found),
        "find"
            if args
                .iter()
                .any(|a| ["-exec", "-ok"].iter().any(|o| a.text.starts_with(o))) =>
        {
            stop(found, "find runs a command")
        }
        _ => {
            let kind = interpreter_name(base);
            if CODE.contains(&kind) {
                if matches!(kind, "make" | "gmake") {
                    for makefile in MAKEFILES {
                        push(found, cx, makefile, Role::Plain);
                    }
                }
                return stop(found, "a build tool or a program that takes code");
            }
            if INTERPRETERS.contains(&kind) {
                return interpreter(kind, args, cx, found);
            }
            any_program(found, cx, args)
        }
    }
}

/// `python3.12` is `python`, `lua5.4` is `lua`: the name without the version after it.
fn interpreter_name(base: &str) -> &str {
    base.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')
}

fn is_duration(text: &str) -> bool {
    let number = text.strip_suffix(['s', 'm', 'h', 'd']).unwrap_or(text);
    !number.is_empty() && number.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// `PROGRAM FILE [ARGS]`, or for a shell, `SHELL -c LINE [ARGS]`.
fn interpreter(kind: &str, args: &[&Word], cx: &Context, found: &mut Found) -> Flow {
    match args {
        [option, line, rest @ ..] if SHELLS.contains(&kind) && option.text == "-c" => {
            if !line.plain() {
                return stop(found, "a shell's -c line that is not plain text");
            }
            let inner = named(
                &line.text,
                &Context {
                    depth: cx.depth + 1,
                    script_dir: None,
                    program_is_named: true,
                    ..*cx
                },
            );
            found.named.extend(inner.named);
            found.nested.extend(inner.nested);
            if let Some(reason) = inner.unresolved {
                found.unresolved(reason);
            }
            any_program(found, cx, rest)
        }
        [file, rest @ ..] if file.plain() && !file.text.starts_with('-') => {
            push(found, cx, &file.text, Role::Plain);
            any_program(found, cx, rest)
        }
        _ => stop(
            found,
            "an interpreter with an option the reader does not model, or no file",
        ),
    }
}

/// `git` with `-c` options only.
fn git(args: &[&Word], cx: &Context, found: &mut Found) -> Flow {
    let mut rest = args;
    loop {
        match rest {
            [option, setting, tail @ ..] if option.text == "-c" => {
                if !setting.plain() {
                    return stop(found, "a git -c setting that is not plain text");
                }
                let (key, value) = match setting.text.split_once('=') {
                    Some((key, value)) => (key, Some(value.to_owned())),
                    None => (setting.text.as_str(), None),
                };
                found.nested.push(Nested {
                    key: key.to_owned(),
                    value,
                });
                rest = tail;
            }
            [option, ..] if option.text.starts_with('-') => {
                return stop(found, "a git option the reader does not model");
            }
            [_subcommand, tail @ ..] => return any_program(found, cx, tail),
            [] => return ControlFlow::Continue(()),
        }
    }
}

/// Any program's arguments.
fn any_program(found: &mut Found, cx: &Context, args: &[&Word]) -> Flow {
    for word in args {
        let text = word.text.as_str();
        if word.data && text == MARK.to_string() || word.unknown.is_some() {
            continue;
        }
        if !word.plain() {
            found.unresolved("a variable or a brace inside an argument");
            continue;
        }
        if let Some(option) = text.strip_prefix("--") {
            if let Some((_, value)) = option.split_once('=') {
                push(found, cx, value, Role::Plain);
            }
            continue;
        }
        if let Some(flags) = text.strip_prefix('-') {
            if flags.contains(['/', '.']) {
                found.unresolved("an option with a path attached");
            }
            continue;
        }
        push(found, cx, text, Role::Plain);
        if let Some((_, value)) = text.split_once('=') {
            push(found, cx, value, Role::Plain);
        }
    }
    ControlFlow::Continue(())
}

/// An assignment's value, from `at`: each part between `:` or blanks names a path.
fn assign(found: &mut Found, cx: &Context, word: &Word, at: usize) {
    if let Some(reason) = &word.unknown {
        found.unresolved(reason.clone());
        return;
    }
    let search_path = word.text.get(..at) == Some("PATH=");
    let value = word.text.get(at..).unwrap_or_default();
    for part in value.split([':', ' ', '\t', '\n']) {
        if part == MARK.to_string() && word.path_var && !word.data {
            continue;
        }
        if part.contains(MARK) {
            found.unresolved("a variable in an assignment");
        } else if part.is_empty() && search_path {
            found.unresolved("an empty entry in PATH, which is the current folder");
        } else {
            push(found, cx, part, Role::Plain);
        }
    }
}

fn push(found: &mut Found, cx: &Context, text: &str, role: Role) {
    if text.is_empty() || text.starts_with('%') || text.contains("://") || matches!(text, "[" | "]")
    {
        return;
    }
    found.named.push(Named {
        path: cx.root.join(text),
        role,
    });
}
