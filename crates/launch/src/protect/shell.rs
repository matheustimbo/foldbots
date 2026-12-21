//! A shell command line read as words, far enough to find the files it names.
//!
//! Git hands a command value with any shell character to `sh -c` (git 2.56.1; measured in
//! `exp/git-facts.out`), so the words are split as sh(1p) splits them ("Token Recognition",
//! "Quoting"): blanks and operators end a word, single quotes keep everything, double quotes
//! keep everything but `$`, `` ` `` and `\`, and a backslash keeps the next character. A
//! backslash before a newline joins the lines.
//!
//! Expansions are followed only where their value is known before the command runs: `$PWD`,
//! `${PWD}`, `$(pwd)`, `$(git rev-parse --show-toplevel)` and `$GIT_WORK_TREE` are the project
//! root, where git runs these commands (measured); `$GIT_PREFIX` is empty there; `$HOME` and
//! `~` are the owner's home, `~user` that user's home as `/etc/passwd` names it. In a hook
//! file, `$(dirname "$0")` is the hook's folder. A key's own variables, such as difftool's
//! `$LOCAL`, are data. Any other `$`, a backquote, a glob, a here-document, a nested shell's
//! `-c`, `eval` or a nested `git -c` leaves the line unresolved: what it runs is not known
//! until it runs.

use std::path::{Path, PathBuf};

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
}

/// How a named path is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Run, read or written.
    Plain,
    /// The folder a `cd` goes to.
    Cd,
    /// A file read by `.` or `source` into the same shell.
    Sourced,
}

/// A path a line names, absolute, not yet resolved.
#[derive(Debug, PartialEq, Eq)]
pub struct Named {
    pub path: PathBuf,
    pub role: Role,
}

/// The paths a line names, and why it is unresolved, if it is. What comes before an unresolved
/// word is still found.
#[derive(Debug, Default)]
pub struct Found {
    pub named: Vec<Named>,
    pub unresolved: Option<String>,
}

/// The paths `line` names.
pub fn named(line: &str, cx: &Context) -> Found {
    let mut found = Found::default();
    let tokens = match lex(line, cx) {
        Ok(tokens) => tokens,
        Err((tokens, reason)) => {
            found.unresolved = Some(reason);
            tokens
        }
    };
    classify(&tokens, cx, &mut found);
    found
}

/// Stands for `$PATH`, or a data variable, inside a word: git config values hold no NUL.
const MARK: char = '\0';

#[derive(Debug, Default)]
struct Word {
    text: String,
    /// Any part was quoted or escaped.
    quoted: bool,
    /// An unquoted `*`, `?` or `[`.
    glob: bool,
    /// Holds `$PATH` at a [`MARK`].
    path_var: bool,
    /// Holds a data variable at a [`MARK`].
    data: bool,
    /// Holds an expansion whose value is not known, and why.
    unknown: Option<String>,
    /// The byte offset just past an unquoted `=` that follows a name: `NAME=value`.
    assignment: Option<usize>,
}

#[derive(Debug)]
enum Token {
    Word(Word),
    Op(&'static str),
}

const OPERATORS: [&str; 16] = [
    "&&", "||", ";;", ">>", "<>", ">|", "&>", ">&", "<&", "|", "&", ";", "(", ")", "<", ">",
];

type Lexed = Result<Vec<Token>, (Vec<Token>, String)>;

fn lex(line: &str, cx: &Context) -> Lexed {
    let chars: Vec<char> = line.chars().collect();
    let mut lexer = Lexer {
        chars: &chars,
        at: 0,
        cx,
        tokens: Vec::new(),
        word: None,
        descriptor_next: false,
    };
    match lexer.run() {
        Ok(()) => Ok(lexer.tokens),
        Err(reason) => {
            lexer.word = None;
            Err((lexer.tokens, reason))
        }
    }
}

struct Lexer<'a> {
    chars: &'a [char],
    at: usize,
    cx: &'a Context<'a>,
    tokens: Vec<Token>,
    word: Option<Word>,
    /// The next word follows `>&` or `<&`: a descriptor's number, not a file.
    descriptor_next: bool,
}

impl Lexer<'_> {
    fn run(&mut self) -> Result<(), String> {
        while let Some(&c) = self.chars.get(self.at) {
            match c {
                ' ' | '\t' => {
                    self.end_word();
                    self.at += 1;
                }
                '\n' => {
                    self.end_word();
                    self.tokens.push(Token::Op(";"));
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
                        None => return Err("a backslash ends the line".into()),
                    }
                    self.at += 2;
                }
                '$' => self.dollar(false)?,
                '`' => return Err("a command substitution in backquotes".into()),
                '|' | '&' | ';' | '(' | ')' | '<' | '>' => self.operator()?,
                '~' if self.tilde_here() => self.tilde()?,
                _ => {
                    self.at += 1;
                    let word = self.word();
                    if matches!(c, '*' | '?' | '[') {
                        word.glob = true;
                    }
                    if c == '=' && word.assignment.is_none() && !word.quoted && is_name(&word.text)
                    {
                        word.assignment = Some(word.text.len() + 1);
                    }
                    word.text.push(c);
                }
            }
        }
        self.end_word();
        Ok(())
    }

    fn word(&mut self) -> &mut Word {
        self.word.get_or_insert_with(Word::default)
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            let descriptor = std::mem::take(&mut self.descriptor_next);
            let number = !word.quoted
                && !word.text.is_empty()
                && word.text.chars().all(|c| c.is_ascii_digit() || c == '-');
            if !(descriptor && number) {
                self.tokens.push(Token::Word(word));
            }
        }
    }

    fn operator(&mut self) -> Result<(), String> {
        let rest = self.text(self.at, self.at + 3);
        if rest.starts_with("<<") {
            return Err("a here-document".into());
        }
        let redirect = matches!(self.chars.get(self.at), Some('<' | '>'));
        let number = self.word.as_ref().is_some_and(|w| {
            !w.quoted && !w.text.is_empty() && w.text.chars().all(|c| c.is_ascii_digit())
        });
        if redirect && number {
            // `2>err`: the number is the descriptor's.
            self.word = None;
        }
        self.end_word();
        let op = OPERATORS
            .iter()
            .find(|op| rest.starts_with(**op))
            .copied()
            .ok_or_else(|| format!("an operator sh does not have at {}", self.at))?;
        self.at += op.chars().count();
        self.descriptor_next = matches!(op, ">&" | "<&");
        self.tokens.push(Token::Op(op));
        Ok(())
    }

    fn single_quoted(&mut self) -> Result<(), String> {
        let start = self.at + 1;
        let close = self
            .find('\'', start)
            .map_err(|_| "a single quote is not closed")?;
        let text = self.text(start, close);
        let word = self.word();
        word.quoted = true;
        word.text.push_str(&text);
        self.at = close + 1;
        Ok(())
    }

    fn double_quoted(&mut self) -> Result<(), String> {
        self.word().quoted = true;
        self.at += 1;
        loop {
            match self.chars.get(self.at).copied() {
                None => return Err("a double quote is not closed".into()),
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
                        None => return Err("a double quote is not closed".into()),
                    }
                    self.at += 2;
                }
                Some('$') => self.dollar(true)?,
                Some('`') => return Err("a command substitution in backquotes".into()),
                Some(c) => {
                    self.word().text.push(c);
                    self.at += 1;
                }
            }
        }
    }

    /// `$` at `self.at`: a variable, `${name}` or `$(command)`.
    fn dollar(&mut self, quoted: bool) -> Result<(), String> {
        let next = self.chars.get(self.at + 1).copied();
        let (value, len) = match next {
            Some('{') => {
                let close = self.find('}', self.at + 2)?;
                let name = self.text(self.at + 2, close);
                let value = if is_name(&name) {
                    self.variable(&name)
                } else {
                    Value::Unknown("a parameter expansion with an operator".into())
                };
                (value, close + 1 - self.at)
            }
            Some('(') => {
                if self.chars.get(self.at + 2) == Some(&'(') {
                    return Err("an arithmetic expansion".into());
                }
                let close = self.closing(self.at + 2)?;
                let inner = self.text(self.at + 2, close);
                let value = if inner.contains(['(', '`']) {
                    Value::Unknown("a nested command substitution".into())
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
            Some(c) if c.is_ascii_digit() || "@*#?-$!".contains(c) => (
                Value::Unknown("a special parameter such as $1 or $@".into()),
                2,
            ),
            _ => (Value::Text("$".into()), 1),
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
            Value::Unknown(reason) => {
                word.unknown.get_or_insert(reason);
            }
        }
        Ok(())
    }

    /// The `)` that closes a `$(` whose text starts at `from`: parentheses are counted outside
    /// single quotes.
    fn closing(&self, from: usize) -> Result<usize, String> {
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
        Err("a command substitution is not closed".into())
    }

    /// Where `close` next is, from `from` on.
    fn find(&self, close: char, from: usize) -> Result<usize, String> {
        self.chars
            .iter()
            .enumerate()
            .skip(from)
            .find(|(_, c)| **c == close)
            .map(|(at, _)| at)
            .ok_or_else(|| format!("a {close} is missing"))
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
            _ => Value::Unknown("a variable whose value is not known".into()),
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
            _ => Value::Unknown("a command substitution".into()),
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

    fn tilde(&mut self) -> Result<(), String> {
        let ends = |c: char| matches!(c, '/' | ':') || " \t\n|&;()<>'\"\\$`".contains(c);
        let len = self.count(self.at + 1, |c| !ends(c));
        let user = self.text(self.at + 1, self.at + 1 + len);
        let home = if user.is_empty() {
            self.cx.home.to_path_buf()
        } else {
            user_home(&user).ok_or("a ~user this system does not name")?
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
    Unknown(String),
}

fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// A user's home as `/etc/passwd` names it. Git and the shell ask the system's user database,
/// which may name more users than the file does; such a user is unresolved here.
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
