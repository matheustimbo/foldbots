//! The blocks of a Markdown text, line by line, as far as they say what is code: quotes, the items of lists, fences,
//! code by its place on the line, and where a paragraph ends, which is as far as words between backticks go.
//!
//! HTML, tables and the addresses of links are read as what they stand in.

/// How deep blocks stand in each other. What goes deeper is read as words.
const DEEP: usize = 64;

/// What a line is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Line {
    /// It begins a paragraph.
    Begins,
    /// It goes on with the paragraph before it.
    GoesOn,
    /// Words by themselves, as a heading is.
    Alone,
    Code,
    /// It holds no words, and what comes after it is no part of the paragraph before it.
    Apart,
    /// It is not over, and more of it may make it something else.
    Unclear,
}

#[derive(Clone, Copy)]
enum Block {
    Quote,
    /// What is in it stands so many columns further in than what the item is in.
    Item(usize),
}

/// The blocks that are open after the lines read so far.
#[derive(Default)]
pub(super) struct Blocks {
    open: Vec<Block>,
    fence: Option<Fence>,
    in_paragraph: bool,
}

impl Blocks {
    /// Reads the next line. One that is not over is the last.
    pub fn read(&mut self, line: &str, is_over: bool) -> Line {
        // Each of these can begin a mark of a block, or be all of it.
        let may_be_a_mark =
            |c: char| c.is_ascii_digit() || c.is_ascii_whitespace() || ">-+*_=#`~.)".contains(c);
        if !is_over && line.chars().all(may_be_a_mark) {
            return Line::Unclear;
        }
        let mut place = Place {
            rest: line,
            column: 0,
        };
        let mut within = 0;
        for block in &self.open {
            let goes_on = match *block {
                Block::Quote => place.takes_quote(),
                Block::Item(_) if place.is_blank() => true,
                Block::Item(inside) => {
                    let is_in = place.indent() >= inside;
                    if is_in {
                        place.skip(inside);
                    }
                    is_in
                }
            };
            if !goes_on {
                break;
            }
            within += 1;
        }
        let mut in_all = within == self.open.len();
        if let Some(fence) = &self.fence {
            if in_all {
                if place.indent() < 4 && fence.is_closed_by(place.rest.trim_ascii()) {
                    self.fence = None;
                }
                return Line::Code;
            }
            // It ends with what it is in.
            self.fence = None;
        }
        loop {
            if place.is_blank() {
                return self.ends(within, Line::Apart);
            }
            let indent = place.indent();
            if indent >= 4 {
                return match self.in_paragraph {
                    true => Line::GoesOn,
                    false => self.ends(within, Line::Code),
                };
            }
            let has_room = within < DEEP;
            if has_room && place.takes_quote() {
                self.begins(within, Block::Quote);
                (within, in_all) = (within + 1, true);
                continue;
            }
            // Only what stands where the paragraph does is a line under it.
            let after_words = self.in_paragraph && in_all;
            // Not empty, for the line is not blank by the same spaces.
            let rest = place.rest.trim_ascii();
            if (after_words && is_underline(rest)) || is_rule(rest) {
                return self.ends(within, Line::Apart);
            }
            if let Some((inside, after)) = place.item(after_words).filter(|_| has_room) {
                self.begins(within, Block::Item(inside));
                (within, in_all) = (within + 1, true);
                place = after;
                continue;
            }
            if let Some(fence) = Fence::opened_by(rest) {
                if !is_over && fence.mark == '`' {
                    return Line::Unclear;
                }
                self.fence = Some(fence);
                return self.ends(within, Line::Code);
            }
            if is_heading(rest) {
                return self.ends(within, Line::Alone);
            }
            if self.in_paragraph {
                return Line::GoesOn;
            }
            self.ends(within, Line::Begins);
            self.in_paragraph = true;
            return Line::Begins;
        }
    }

    /// The paragraph ends, and every block after the first `within`.
    fn ends(&mut self, within: usize, line: Line) -> Line {
        self.open.truncate(within);
        self.in_paragraph = false;
        line
    }

    fn begins(&mut self, within: usize, block: Block) {
        self.ends(within, Line::Apart);
        self.open.push(block);
    }
}

/// Where the reading of a line is.
#[derive(Clone, Copy)]
struct Place<'a> {
    rest: &'a str,
    /// A tab goes to the next column that four divides. One that is taken in part is still in `rest`.
    column: usize,
}

impl Place<'_> {
    fn is_blank(&self) -> bool {
        self.rest.bytes().all(|b| b.is_ascii_whitespace())
    }

    /// How many columns are empty from here on.
    fn indent(&self) -> usize {
        let mut column = self.column;
        for byte in self.rest.bytes() {
            column += match byte {
                b' ' => 1,
                b'\t' => 4 - column % 4,
                _ => break,
            };
        }
        column - self.column
    }

    /// Goes past so many columns, as far as they are empty.
    fn skip(&mut self, mut columns: usize) {
        while columns > 0 {
            let wide = match self.rest.as_bytes().first() {
                Some(b' ') => 1,
                Some(b'\t') => 4 - self.column % 4,
                _ => return,
            };
            if wide <= columns {
                self.rest = &self.rest[1..];
            }
            let taken = wide.min(columns);
            self.column += taken;
            columns -= taken;
        }
    }

    /// Goes past the mark of a quote, when it stands here.
    fn takes_quote(&mut self) -> bool {
        let indent = self.indent();
        let mut after = *self;
        after.skip(indent);
        let Some(rest) = after.rest.strip_prefix('>').filter(|_| indent < 4) else {
            return false;
        };
        after.rest = rest;
        after.column += 1;
        after.skip(1);
        *self = after;
        true
    }

    /// The item of a list that begins here: how far in it is, and where what it holds begins. In a paragraph only one
    /// that holds something begins a list, and by numbers only from 1 on.
    fn item(&self, after_words: bool) -> Option<(usize, Self)> {
        let indent = self.indent();
        let mut after = *self;
        after.skip(indent);
        let digits = after.rest.bytes().take_while(u8::is_ascii_digit).count();
        let mark = match after.rest.as_bytes().get(digits)? {
            b'-' | b'+' | b'*' if digits == 0 => 1,
            b'.' | b')' if (1..=9).contains(&digits) => digits + 1,
            _ => return None,
        };
        if after_words && digits > 0 && after.rest[..digits].parse() != Ok(1) {
            return None;
        }
        after.rest = &after.rest[mark..];
        after.column += mark;
        if after.is_blank() {
            return (!after_words).then_some((indent + mark + 1, after));
        }
        let empty = match after.indent() {
            0 => return None,
            // The rest of them are of the code that it holds.
            5.. => 1,
            columns => columns,
        };
        after.skip(empty);
        Some((indent + mark + empty, after))
    }
}

struct Fence {
    mark: char,
    long: usize,
}

impl Fence {
    fn opened_by(line: &str) -> Option<Self> {
        let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let rest = line.trim_start_matches(mark);
        let long = line.len() - rest.len();
        // Backticks after the first ones make it words between backticks.
        let is_one = long >= 3 && (mark == '~' || !rest.contains('`'));
        is_one.then_some(Self { mark, long })
    }

    fn is_closed_by(&self, line: &str) -> bool {
        line.len() >= self.long && line.chars().all(|c| c == self.mark)
    }
}

/// Whether this makes a heading of the paragraph above it.
fn is_underline(line: &str) -> bool {
    line.bytes().all(|b| b == b'=') || line.bytes().all(|b| b == b'-')
}

/// Whether this is a line from side to side.
fn is_rule(line: &str) -> bool {
    let mark = line.as_bytes()[0];
    let is_so = |b: u8| b == mark || b.is_ascii_whitespace();
    matches!(mark, b'-' | b'*' | b'_')
        && line.bytes().all(is_so)
        && line.bytes().filter(|b| *b == mark).count() >= 3
}

fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('#');
    (1..=6).contains(&(line.len() - rest.len()))
        && (rest.is_empty() || rest.starts_with([' ', '\t']))
}
