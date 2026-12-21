//! A shell command line read as commands and words, to find the files it may name. This is a
//! finder for the protected list, a best effort: it decides nothing about whether the owner is
//! told (`inert` does), and where it is unsure it protects more.
//!
//! Git hands a command value with a space or any shell character to `sh -c` (git 2.56.1;
//! measured in `exp/git-facts.out`). `/bin/sh` on the machine this was written on is bash 5.3 in
//! its POSIX mode (`round5/exp/shell-facts.out`); dash was not tested. The lexer reads:
//!
//! - Words: plain characters; single quotes; double quotes holding plain text and the
//!   expansions below; a backslash before any character; a backslash before a newline, which
//!   joins the lines; a comment from a `#` that starts a word.
//! - Operators: `;`, `&&`, `||`, `|`, a newline, `(` and `)` for a subshell and in `name()`
//!   for a function; the redirections `<`, `>` and `>>` to a file, with or without a
//!   descriptor's number before them, and `<&` and `>&` to a descriptor's number or `-`.
//! - Expansions with a known value where git runs a command: `$PWD`, `${PWD}`, `$(pwd)`,
//!   `$(git rev-parse --show-toplevel)` and `$GIT_WORK_TREE` stand for the project root,
//!   `$GIT_PREFIX` for nothing, `$HOME` and `~` for the owner's home, `~user` for that user's home
//!   as `/etc/passwd` names it; in a hook file, `$(dirname "$0")` for the hook's folder. A key's
//!   own variables, such as difftool's `$LOCAL`, and `$PATH` stand for nothing. A word holding
//!   any other variable or substitution is skipped. A function, an alias or an assignment in the
//!   line can change what these stand for: the reader does not follow that.
//! - Commands, read in `classify`.
//!
//! Any other form (`$'...'`, `$"..."`, a backquote, a glob, a brace inside a word, a
//! here-document, process substitution, arithmetic, `&`, `;;`, `|&`, `&>`, `<>`, `>|`) ends the
//! reading of the line there; what came before is still found.

use std::path::{Path, PathBuf};

/// How deep a line may hold another line (`sh -c`, or a `git -c` value that is a command).
pub const MAX_DEPTH: usize = 4;

/// What a line's expansions stand for.
pub struct Context<'a> {
    /// The project root, as the settings name it.
    pub root: &'a Path,
    /// The owner's home, as the owner's git sees it.
    pub home: &'a Path,
    /// Variables whose value is data the key's program gets, such as difftool's `LOCAL`.
    pub data: &'a [&'a str],
    /// The folder of the file this line comes from, when it is a hook file.
    pub script_dir: Option<&'a Path>,
    /// The line's first program is no file: git runs `git credential-<name>` for it.
    pub program_is_named: bool,
    /// How many lines this one is inside.
    pub depth: usize,
}

/// How a named path is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Run, read or written.
    Plain,
    /// A file read by `.` or `source` into the same shell.
    Sourced,
}

/// A path a line names, absolute, not yet resolved.
#[derive(Debug, PartialEq, Eq)]
pub struct Named {
    pub path: PathBuf,
    pub role: Role,
}

/// A setting a `git -c key=value` in the line gives git; no value is a boolean true.
#[derive(Debug, PartialEq, Eq)]
pub struct Nested {
    pub key: String,
    pub value: Option<String>,
}

/// The paths a line may name, and the git settings it passes. A part the reader does not model
/// ends the reading of the line there; what came before is still found.
#[derive(Debug, Default)]
pub struct Found {
    pub named: Vec<Named>,
    pub nested: Vec<Nested>,
}

/// The lexer stopped at a form it does not model.
struct Stop;

/// The paths `line` names.
pub fn named(line: &str, cx: &Context) -> Found {
    let mut found = Found::default();
    if cx.depth > MAX_DEPTH {
        return found;
    }
    classify(&lex(line, cx), cx, &mut found);
    found
}

/// Stands for `$PATH`, or a data variable, inside a word: git config values hold no NUL.
const MARK: char = '\0';

#[derive(Debug, Default)]
struct Word {
    text: String,
    /// Any part was quoted or escaped.
    quoted: bool,
    /// Holds `$PATH` at a [`MARK`].
    path_var: bool,
    /// Holds a data variable at a [`MARK`].
    data: bool,
    /// Holds an expansion whose value is not known.
    unknown: bool,
    /// The byte offset just past an unquoted `=` that follows a name: `NAME=value`.
    assignment: Option<usize>,
    /// Holds an unquoted `[`, which only the whole word `[` may.
    bracket: bool,
    /// Holds an unquoted `{` or `}`, which only a whole word may: `{` or `}`.
    brace: bool,
}

impl Word {
    /// Its text is all it stands for.
    fn plain(&self) -> bool {
        !self.unknown && !self.path_var && !self.data && !self.brace
    }
}

#[derive(Debug)]
enum Token {
    Word(Word),
    /// `;`, `&&`, `||`, `|`, a newline, `(` or `)`: ends a command.
    Control,
    /// `<`, `>` or `>>`: the next word is a file.
    ToFile,
    /// `<&` or `>&`: the next word is a descriptor's number or `-`.
    ToDescriptor,
}

/// The tokens of `line`, up to the first form the reader does not model.
fn lex(line: &str, cx: &Context) -> Vec<Token> {
    let chars: Vec<char> = line.chars().collect();
    let mut lexer = Lexer {
        chars: &chars,
        at: 0,
        cx,
        tokens: Vec::new(),
        word: None,
    };
    let _ = lexer.run();
    lexer.tokens
}

struct Lexer<'a> {
    chars: &'a [char],
    at: usize,
    cx: &'a Context<'a>,
    tokens: Vec<Token>,
    word: Option<Word>,
}

impl Lexer<'_> {
    fn run(&mut self) -> Result<(), Stop> {
        while let Some(&c) = self.chars.get(self.at) {
            match c {
                ' ' | '\t' => {
                    self.end_word()?;
                    self.at += 1;
                }
                '\n' => {
                    self.end_word()?;
                    self.tokens.push(Token::Control);
                    self.at += 1;
                }
                '#' if self.word.is_none() => {
                    while self.chars.get(self.at).is_some_and(|&c| c != '\n') {
                        self.at += 1;
                    }
                }
                '\'' => self.single_quoted()?,
                '"' => self.double_quoted()?,
                '\\' => {
                    match self.chars.get(self.at + 1) {
                        Some('\n') => {}
                        Some(&next) => {
                            let word = self.word();
                            word.quoted = true;
                            word.text.push(next);
                        }
                        None => return Err(Stop),
                    }
                    self.at += 2;
                }
                '$' => self.dollar(false)?,
                '`' => return Err(Stop),
                '(' => self.open()?,
                '|' | '&' | ';' | ')' | '<' | '>' => self.operator()?,
                '*' | '?' => return Err(Stop),
                '~' if self.tilde_here() => self.tilde()?,
                _ => {
                    self.at += 1;
                    let word = self.word();
                    match c {
                        '[' => word.bracket = true,
                        '{' | '}' => word.brace = true,
                        '=' if word.assignment.is_none() && !word.quoted && is_name(&word.text) => {
                            word.assignment = Some(word.text.len() + 1);
                        }
                        _ => {}
                    }
                    word.text.push(c);
                }
            }
        }
        self.end_word()
    }

    fn word(&mut self) -> &mut Word {
        self.word.get_or_insert_with(Word::default)
    }

    fn end_word(&mut self) -> Result<(), Stop> {
        let Some(word) = self.word.take() else {
            return Ok(());
        };
        if word.bracket && word.text != "[" {
            return Err(Stop);
        }
        if word.brace && !matches!(word.text.as_str(), "{" | "}") {
            return Err(Stop);
        }
        self.tokens.push(Token::Word(word));
        Ok(())
    }

    /// `(`: a subshell, or right after a name, `name()`, a function.
    fn open(&mut self) -> Result<(), Stop> {
        let next = self.chars.get(self.at + 1).copied();
        match self.word.take() {
            Some(word) => {
                let function = !word.quoted && is_name(&word.text) && next == Some(')');
                if !function {
                    return Err(Stop);
                }
                self.tokens.push(Token::Word(word));
                self.tokens.extend([Token::Control, Token::Control]);
                self.at += 2;
            }
            None if next == Some('(') => return Err(Stop),
            None => {
                self.tokens.push(Token::Control);
                self.at += 1;
            }
        }
        Ok(())
    }

    fn operator(&mut self) -> Result<(), Stop> {
        let first = self.chars.get(self.at).copied().unwrap_or_default();
        let next = self.chars.get(self.at + 1).copied();
        let (token, len) = match (first, next) {
            ('&', Some('&')) | ('|', Some('|')) => (Token::Control, 2),
            ('|', Some('&')) => return Err(Stop),
            ('|', _) | (';' | ')', _) if !matches!((first, next), (';', Some(';' | '&'))) => {
                (Token::Control, 1)
            }
            ('<' | '>', Some('&')) => (Token::ToDescriptor, 2),
            ('>', Some('>')) => (Token::ToFile, 2),
            ('<' | '>', next) if !matches!(next, Some('<' | '>' | '|' | '(')) => (Token::ToFile, 1),
            _ => return Err(Stop),
        };
        let descriptor = self.word.as_ref().is_some_and(|w| {
            !w.quoted && !w.text.is_empty() && w.text.chars().all(|c| c.is_ascii_digit())
        });
        if descriptor && !matches!(token, Token::Control) {
            // `2>err`: the number is the descriptor's.
            self.word = None;
        }
        self.end_word()?;
        self.at += len;
        self.tokens.push(token);
        Ok(())
    }

    fn single_quoted(&mut self) -> Result<(), Stop> {
        let start = self.at + 1;
        let close = self.find('\'', start).map_err(|_| Stop)?;
        let text = self.text(start, close);
        let word = self.word();
        word.quoted = true;
        word.text.push_str(&text);
        self.at = close + 1;
        Ok(())
    }

    fn double_quoted(&mut self) -> Result<(), Stop> {
        self.word().quoted = true;
        self.at += 1;
        loop {
            match self.chars.get(self.at).copied() {
                None => return Err(Stop),
                Some('"') => {
                    self.at += 1;
                    return Ok(());
                }
                Some('\\') => {
                    match self.chars.get(self.at + 1).copied() {
                        Some('\n') => {}
                        Some(next @ ('$' | '`' | '"' | '\\')) => self.word().text.push(next),
                        Some(next) => {
                            let word = self.word();
                            word.text.push('\\');
                            word.text.push(next);
                        }
                        None => return Err(Stop),
                    }
                    self.at += 2;
                }
                Some('$') => self.dollar(true)?,
                Some('`') => return Err(Stop),
                Some(c) => {
                    self.word().text.push(c);
                    self.at += 1;
                }
            }
        }
    }

    /// `$` at `self.at`: a variable, `${name}` or `$(command)`. Any other `$` is a form the
    /// reader does not model.
    fn dollar(&mut self, quoted: bool) -> Result<(), Stop> {
        let next = self.chars.get(self.at + 1).copied();
        let (value, len) = match next {
            Some('{') => {
                let close = self.find('}', self.at + 2)?;
                let name = self.text(self.at + 2, close);
                let value = if is_name(&name) {
                    self.variable(&name)
                } else {
                    Value::Unknown
                };
                (value, close + 1 - self.at)
            }
            Some('(') => {
                if self.chars.get(self.at + 2) == Some(&'(') {
                    return Err(Stop);
                }
                let close = self.closing(self.at + 2)?;
                let inner = self.text(self.at + 2, close);
                let value = if inner.contains(['(', '`']) {
                    Value::Unknown
                } else {
                    self.substitution(&inner)
                };
                (value, close + 1 - self.at)
            }
            Some(c) if c == '_' || c.is_ascii_alphabetic() => {
                let len = self.count(self.at + 1, |c| c == '_' || c.is_ascii_alphanumeric());
                let name = self.text(self.at + 1, self.at + 1 + len);
                (self.variable(&name), len + 1)
            }
            Some(c) if c.is_ascii_digit() || "@*#?-$!".contains(c) => (Value::Unknown, 2),
            _ => return Err(Stop),
        };
        self.at += len;
        let word = self.word();
        word.quoted |= quoted;
        match value {
            Value::Text(text) => word.text.push_str(&text),
            Value::Path => {
                word.path_var = true;
                word.text.push(MARK);
            }
            Value::Data => {
                word.data = true;
                word.text.push(MARK);
            }
            Value::Unknown => word.unknown = true,
        }
        Ok(())
    }

    /// The `)` that closes a `$(` whose text starts at `from`: parentheses are counted outside
    /// single quotes.
    fn closing(&self, from: usize) -> Result<usize, Stop> {
        let mut depth = 1;
        let mut quoted = false;
        for (at, &c) in self.chars.iter().enumerate().skip(from) {
            match c {
                '\'' => quoted = !quoted,
                '(' if !quoted => depth += 1,
                ')' if !quoted => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(at);
                    }
                }
                _ => {}
            }
        }
        Err(Stop)
    }

    /// Where `close` next is, from `from` on.
    fn find(&self, close: char, from: usize) -> Result<usize, Stop> {
        self.chars
            .iter()
            .enumerate()
            .skip(from)
            .find(|(_, c)| **c == close)
            .map(|(at, _)| at)
            .ok_or(Stop)
    }

    /// The text from `from` up to `to`, not included.
    fn text(&self, from: usize, to: usize) -> String {
        self.chars
            .iter()
            .skip(from)
            .take(to.saturating_sub(from))
            .collect()
    }

    /// How many characters from `from` on are `wanted`.
    fn count(&self, from: usize, wanted: impl Fn(char) -> bool) -> usize {
        self.chars
            .iter()
            .skip(from)
            .take_while(|c| wanted(**c))
            .count()
    }

    fn variable(&self, name: &str) -> Value {
        let root = || Value::Text(self.cx.root.display().to_string());
        match name {
            "PWD" | "GIT_WORK_TREE" => root(),
            "GIT_PREFIX" => Value::Text(String::new()),
            "HOME" => Value::Text(self.cx.home.display().to_string()),
            "PATH" => Value::Path,
            _ if self.cx.data.contains(&name) => Value::Data,
            _ => Value::Unknown,
        }
    }

    fn substitution(&self, inner: &str) -> Value {
        let words: Vec<&str> = inner.split_whitespace().collect();
        match (words.as_slice(), self.cx.script_dir) {
            (["pwd"] | ["git", "rev-parse", "--show-toplevel"], _) => {
                Value::Text(self.cx.root.display().to_string())
            }
            (
                ["dirname", "\"$0\""] | ["dirname", "--", "\"$0\""] | ["dirname", "$0"],
                Some(dir),
            ) => Value::Text(dir.display().to_string()),
            _ => Value::Unknown,
        }
    }

    /// A `~` starts a tilde prefix at a word's start, and after the `=` or a `:` of an
    /// assignment's value.
    fn tilde_here(&self) -> bool {
        match &self.word {
            None => true,
            Some(word) => {
                word.assignment.is_some()
                    && !word.quoted
                    && (word.text.ends_with('=') || word.text.ends_with(':'))
            }
        }
    }

    fn tilde(&mut self) -> Result<(), Stop> {
        let ends = |c: char| matches!(c, '/' | ':') || " \t\n|&;()<>'\"\\$`".contains(c);
        let len = self.count(self.at + 1, |c| !ends(c));
        let user = self.text(self.at + 1, self.at + 1 + len);
        let home = if user.is_empty() {
            self.cx.home.to_path_buf()
        } else {
            user_home(&user).ok_or(Stop)?
        };
        self.at += len + 1;
        self.word().text.push_str(&home.display().to_string());
        Ok(())
    }
}

enum Value {
    Text(String),
    Path,
    Data,
    Unknown,
}

fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// A user's home as `/etc/passwd` names it. Git and the shell ask the system's user database,
/// which may name more users than the file does; such a user ends the reading of the line.
pub fn user_home(user: &str) -> Option<PathBuf> {
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        let home = fields.nth(4)?;
        (name == user && fields.next().is_some()).then(|| PathBuf::from(home))
    })
}

mod classify;

use classify::classify;

#[cfg(test)]
mod tests;
