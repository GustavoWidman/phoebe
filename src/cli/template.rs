//! what a line says once what differs from one time to the next is left out:
//! numbers, names in quotes, values

use std::collections::BTreeSet;

/// the most values a pattern spells out, and how long each may be
const SPELLED: usize = 3;
const SHORT: usize = 24;

/// a part of a line: one that every line of a kind has, or a place where they
/// may differ and the values some had there
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Literal(String),
    Varies(BTreeSet<String>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Template(Vec<Piece>);

/// what parts one word from the next
fn parts(c: char) -> bool {
    c.is_whitespace() || is_quote(c) || "()[]{}<>,;|=".contains(c)
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'' | '`')
}

impl Template {
    /// of `text` and the `fields` logged beside it. these vary: what is in
    /// quotes, a value after a `=` and every word with a digit in it
    pub fn read(text: &str, fields: &[(String, String)]) -> Self {
        let mut template = Self::default();
        let mut rest = text;
        // the character before what is left
        let mut last = ' ';
        while let Some(c) = rest.chars().next() {
            let quoted = match is_quote(c) && !last.is_alphanumeric() {
                true => inside(rest, c),
                false => None,
            };
            let word = &rest[..rest.find(parts).unwrap_or(rest.len())];
            let read = match (quoted, word.is_empty()) {
                (Some(quoted), _) => {
                    template.literal(&rest[..1]);
                    template.varies(quoted);
                    template.literal(&rest[..1]);
                    quoted.len() + 2
                }
                (None, true) => {
                    template.literal(&rest[..c.len_utf8()]);
                    c.len_utf8()
                }
                (None, false) => {
                    let (value, end) = word.split_at(word.trim_end_matches(['.', ':']).len());
                    match !value.is_empty() && (last == '=' || differs(value)) {
                        true => template.varies(value),
                        false => template.literal(value),
                    }
                    template.literal(end);
                    word.len()
                }
            };
            last = rest[..read].chars().next_back().unwrap_or(' ');
            rest = &rest[read..];
        }
        for (at, (name, value)) in fields.iter().enumerate() {
            template.literal(if at == 0 { "  " } else { " " });
            template.literal(name);
            template.literal("=");
            template.varies(value);
        }
        template
    }

    fn literal(&mut self, text: &str) {
        match self.0.last_mut() {
            _ if text.is_empty() => {}
            Some(Piece::Literal(literal)) => literal.push_str(text),
            _ => self.0.push(Piece::Literal(text.to_owned())),
        }
    }

    fn varies(&mut self, value: &str) {
        self.0.push(Piece::Varies([value.to_owned()].into()));
    }

    /// the same for every line of its kind: its literals and where between
    /// them it varies
    pub fn kind(&self) -> String {
        let literals = self.0.iter().map(|piece| match piece {
            Piece::Literal(literal) => literal,
            Piece::Varies(_) => "\0",
        });
        literals.collect()
    }

    /// takes on the values of another of its kind, as far as they are spelled
    pub fn learn(&mut self, other: Self) {
        for pieces in self.0.iter_mut().zip(other.0) {
            if let (Piece::Varies(values), Piece::Varies(more)) = pieces
                && values.len() <= SPELLED
            {
                values.extend(more);
            }
        }
    }

    /// what its lines share: a value itself where it is the same in all, the
    /// few there are as `{a|b}`, and `<*>` for more
    pub fn pattern(&self) -> String {
        let pieces = self.0.iter().map(|piece| match piece {
            Piece::Literal(literal) => literal.clone(),
            Piece::Varies(values) => {
                let short = values.iter().all(|value| value.chars().count() <= SHORT);
                let spelled: Vec<&str> = values.iter().map(String::as_str).collect();
                match spelled.as_slice() {
                    [value] => (*value).to_owned(),
                    several if short && several.len() <= SPELLED => {
                        format!("{{{}}}", several.join("|"))
                    }
                    _ => "<*>".to_owned(),
                }
            }
        });
        pieces.collect()
    }
}

/// what the quote `text` begins with holds, unless it is an apostrophe or is
/// never closed
fn inside(text: &str, quote: char) -> Option<&str> {
    let inside = &text[1..];
    let mut escaped = false;
    for (at, c) in inside.char_indices() {
        let next = inside[at + c.len_utf8()..].chars().next();
        if c == quote && !escaped && !next.is_some_and(char::is_alphanumeric) {
            return Some(&inside[..at]);
        }
        escaped = c == '\\' && !escaped;
    }
    None
}

/// whether a word is one of many: it has a digit in it, or is an id that
/// happens to have none
fn differs(word: &str) -> bool {
    word.contains(|c: char| c.is_ascii_digit())
        || (word.len() >= 6 && word.chars().all(|c| c.is_ascii_hexdigit()))
}
