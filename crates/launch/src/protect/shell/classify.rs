//! The commands of a lexed line, read for the files they may name. This finds; it does not
//! judge whether the line is safe (`inert` alone decides whether the owner is told), and where
//! it is unsure it protects more:
//!
//! - every program word and every plain argument is a path from the project root;
//! - `--option=value` protects the value, `name=value` the word, the value, and each part of
//!   the value between `:` or blanks; a short option with a `/` or `.` in what follows its
//!   letter protects that rest (`-fbuild/Makefile`);
//! - a quoted word that holds a blank is also read as a line of its own (`sh -c './x arg'`);
//! - `.` and `source` read their file like a hook file; `make` protects its makefiles; every
//!   `git -c key=value` is read as a value of that key.

use super::{Context, Found, MARK, Named, Nested, Role, Token, Word, named};

/// Reserved words that may come before a command.
const RESERVED: [&str; 12] = [
    "if", "then", "elif", "else", "fi", "while", "until", "do", "done", "!", "{", "}",
];

const MAKEFILES: [&str; 3] = ["GNUmakefile", "makefile", "Makefile"];

pub(super) fn classify(tokens: &[Token], cx: &Context, found: &mut Found) {
    let mut words: Vec<&Word> = Vec::new();
    let mut first = true;
    let mut tokens = tokens.iter();
    while let Some(token) = tokens.next() {
        match token {
            Token::Word(word) => words.push(word),
            Token::Control => {
                command(&words, cx, found, std::mem::replace(&mut first, false));
                words.clear();
            }
            Token::ToFile | Token::ToDescriptor => {
                if let Some(Token::Word(target)) = tokens.next() {
                    argument(found, cx, target);
                }
            }
        }
    }
    command(&words, cx, found, first);
}

/// One simple command: its reserved words, its assignments, then what it runs.
fn command(words: &[&Word], cx: &Context, found: &mut Found, first: bool) {
    let mut rest = words;
    while let [word, tail @ ..] = rest {
        if word.quoted || !RESERVED.contains(&word.text.as_str()) {
            break;
        }
        rest = tail;
    }
    while let [word, tail @ ..] = rest {
        if word.assignment.is_none() {
            break;
        }
        argument(found, cx, word);
        rest = tail;
    }
    let Some((program, args)) = rest.split_first() else {
        return;
    };
    // A credential helper's first name is no file: git runs `git credential-<name>` for it.
    if !first || cx.program_is_named {
        argument(found, cx, program);
    }
    let text = program.text.as_str();
    let base = text.rsplit('/').next().unwrap_or(text);
    match base {
        "." | "source" => {
            if let Some(file) = args.first().filter(|file| file.plain()) {
                push(found, cx, &file.text, Role::Sourced);
            }
        }
        "make" | "gmake" => {
            for makefile in MAKEFILES {
                push(found, cx, makefile, Role::Plain);
            }
        }
        "git" => git(args, found),
        _ => {}
    }
    for arg in args {
        argument(found, cx, arg);
    }
}

/// Every `-c key[=value]` in a git command line.
fn git(args: &[&Word], found: &mut Found) {
    for pair in args.windows(2) {
        let [option, setting] = pair else { continue };
        if option.text == "-c" && setting.plain() {
            let (key, value) = match setting.text.split_once('=') {
                Some((key, value)) => (key, Some(value.to_owned())),
                None => (setting.text.as_str(), None),
            };
            found.nested.push(Nested {
                key: key.to_owned(),
                value,
            });
        }
    }
}

/// One word that may name a path.
fn argument(found: &mut Found, cx: &Context, word: &Word) {
    let text = word.text.as_str();
    if word.unknown || word.data && text == MARK.to_string() {
        return;
    }
    if word.quoted && text.contains([' ', '\t', '\n']) {
        let inner = named(
            text,
            &Context {
                depth: cx.depth + 1,
                script_dir: None,
                program_is_named: true,
                ..*cx
            },
        );
        found.named.extend(inner.named);
        found.nested.extend(inner.nested);
    }
    if !word.plain() {
        if let Some(at) = word.assignment {
            assign(found, cx, text.get(at..).unwrap_or_default());
        }
        return;
    }
    if let Some(option) = text.strip_prefix("--") {
        if let Some((_, value)) = option.split_once('=') {
            assign(found, cx, value);
        }
        return;
    }
    if let Some(flags) = text.strip_prefix('-') {
        let rest: String = flags.chars().skip(1).collect();
        if rest.contains(['/', '.']) {
            push(found, cx, &rest, Role::Plain);
        }
        return;
    }
    push(found, cx, text, Role::Plain);
    if let Some((_, value)) = text.split_once('=') {
        assign(found, cx, value);
    }
}

/// A value that may be a list: the whole, and each part between `:` or blanks. `$PATH` and data
/// variables stand for nothing here.
fn assign(found: &mut Found, cx: &Context, value: &str) {
    if !value.contains(MARK) {
        push(found, cx, value, Role::Plain);
    }
    for part in value.split([':', ' ', '\t', '\n']) {
        if !part.contains(MARK) {
            push(found, cx, part, Role::Plain);
        }
    }
}

fn push(found: &mut Found, cx: &Context, text: &str, role: Role) {
    if text.is_empty() {
        return;
    }
    found.named.push(Named {
        path: cx.root.join(text),
        role,
    });
}
