//! The words of a lexed line, read for the paths they name.

use super::{Context, Found, MARK, Named, Role, Token, Word};

/// Words a shell reads as its grammar's, never as a program.
const RESERVED: [&str; 18] = [
    "if", "then", "else", "elif", "fi", "do", "done", "case", "esac", "while", "until", "for",
    "in", "!", "{", "}", "[[", "]]",
];

/// Commands sh runs itself, before any search of `PATH` (sh(1p), "Command Search and
/// Execution"), so their name is no file.
const BUILTINS: [&str; 33] = [
    ".", ":", "break", "continue", "eval", "exec", "exit", "export", "readonly", "return", "set",
    "shift", "times", "trap", "unset", "alias", "cd", "command", "false", "getopts", "hash",
    "local", "pwd", "read", "true", "type", "ulimit", "umask", "unalias", "wait", "echo", "printf",
    "test",
];

/// Builtins whose arguments are never files they run or read: what they print, a status, a
/// name, or what `test` compares (a file `test` only looks at decides no program).
const DATA_ARGUMENTS: [&str; 24] = [
    "echo", "printf", "exit", "return", "shift", "set", "unset", "export", "readonly", "local",
    "wait", "trap", "umask", "ulimit", "alias", "unalias", "type", "hash", "getopts", "read",
    "break", "continue", "test", "[",
];

/// Shells whose `-c` runs a line of its own.
const SHELLS: [&str; 5] = ["sh", "bash", "dash", "zsh", "ksh"];

pub(super) fn classify(tokens: &[Token], cx: &Context, found: &mut Found) {
    let unresolved = |found: &mut Found, reason: String| {
        if found.unresolved.is_none() {
            found.unresolved = Some(reason);
        }
    };
    let mut at_command = true;
    let mut assigning = false;
    let mut program: Option<&str> = None;
    let mut first_arg = true;
    let mut first_program = true;
    let mut redirected = false;
    for token in tokens {
        let word = match token {
            Token::Op(op) => {
                redirected = matches!(*op, "<" | ">" | ">>" | "<>" | ">|" | "&>" | ">&" | "<&");
                if !redirected {
                    at_command = true;
                    assigning = false;
                    program = None;
                }
                continue;
            }
            Token::Word(word) => word,
        };
        if std::mem::take(&mut redirected) && word.unknown.is_none() && !word.path_var && !word.data
        {
            candidates(found, cx, word, Role::Plain);
            continue;
        }
        let text = word.text.as_str();
        if let Some(reason) = &word.unknown {
            unresolved(found, reason.clone());
            at_command = false;
            continue;
        }
        if word.data && text == MARK.to_string() {
            at_command = false;
            continue;
        }
        if let Some(value) = word.assignment.filter(|_| at_command || assigning) {
            for part in text.get(value..).unwrap_or_default().split(':') {
                if part == MARK.to_string() && word.path_var && !word.data {
                    continue;
                }
                if part.contains(MARK) {
                    unresolved(found, "a variable in an assignment".into());
                    continue;
                }
                push(found, cx, part, Role::Plain);
            }
            continue;
        }
        if word.path_var || word.data {
            unresolved(found, "a variable inside a word".into());
            continue;
        }
        if at_command {
            if !word.quoted && RESERVED.contains(&text) {
                continue;
            }
            at_command = false;
            first_arg = true;
            program = Some(text);
            assigning = matches!(text, "export" | "readonly" | "local");
            if matches!(text, "eval") {
                unresolved(found, "eval".into());
            }
            let skip = std::mem::replace(&mut first_program, false) && !cx.program_is_named;
            if !(skip || BUILTINS.contains(&text) || text == "[" || text == "source") {
                candidates(found, cx, word, Role::Plain);
            }
            continue;
        }
        let first = std::mem::replace(&mut first_arg, false);
        match program {
            Some("cd") if text.starts_with('-') => first_arg = first,
            Some("cd") if first => push(found, cx, text, Role::Cd),
            Some("." | "source") if first => push(found, cx, text, Role::Sourced),
            Some(shell) if SHELLS.contains(&shell) && is_option_with(text, 'c') => {
                unresolved(found, format!("{shell}'s -c runs a line of its own"));
            }
            Some("git") if text == "-c" || text.starts_with("--config-env") => {
                unresolved(found, "a nested git -c".into());
            }
            Some(builtin) if DATA_ARGUMENTS.contains(&builtin) => {}
            _ => candidates(found, cx, word, Role::Plain),
        }
    }
    if program == Some("cd") && first_arg {
        unresolved(found, "a cd to the home folder".into());
    }
}

fn is_option_with(text: &str, option: char) -> bool {
    text.strip_prefix('-')
        .is_some_and(|flags| !flags.starts_with('-') && flags.contains(option))
}

/// The files a word may name: the word, and its text after the first `=`.
fn candidates(found: &mut Found, cx: &Context, word: &Word, role: Role) {
    let text = word.text.as_str();
    if word.glob && !matches!(text, "[" | "]") {
        if found.unresolved.is_none() {
            found.unresolved = Some("a glob".into());
        }
        return;
    }
    if text.starts_with('-') {
        if let Some((_, value)) = text.split_once('=') {
            push(found, cx, value, role);
        }
        return;
    }
    push(found, cx, text, role);
    if let Some((_, value)) = text.split_once('=') {
        push(found, cx, value, role);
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
