//! what one stored line says. most programs write a time and a level of
//! their own before the message, or the whole line as JSON or logfmt, and
//! the journal files nearly all of it at info. [read] takes such a line apart
//! into its level, its message and the fields beside it. nothing is lost:
//! what it leaves out of the message is the row's own time or level, or is
//! among the fields

mod json;
mod pairs;
mod stamp;

use std::borrow::Cow;

use self::stamp::{Clock, Stamp};
use crate::web::wire::{Level, Ms};

/// a line as it is stored, and what its labels say of it
#[derive(Clone, Copy, Debug)]
pub struct Written<'a> {
    pub line: &'a str,
    pub at: Ms,
    pub machine: &'a str,
    /// the level the journal filed it at; a line from a file has none
    pub filed: Option<Level>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub level: Level,
    /// the message alone
    pub text: String,
    /// what the program logged beside it, in its order
    pub fields: Vec<(String, String)>,
    /// it carries on the line before it
    pub more: bool,
}

/// the line taken apart; none for one that says nothing: an empty one, or a
/// logger's note about its own rate limit
pub fn read(written: Written) -> Option<Reading> {
    let line = plain(written.line);
    let line = line.as_ref();
    let body = line.trim_start();
    if body.is_empty() {
        return None;
    }
    let mut head = Head {
        written,
        stamped: false,
        named: None,
        fields: Vec::new(),
    };
    if body.starts_with('{')
        && body.ends_with('}')
        && let Some(object) = json::object(body)
        && let Some(text) = head.message(object)
    {
        return Some(head.reading(text, false));
    }
    if body.starts_with("+ ") || body.starts_with("++") {
        let command = body.trim_start_matches('+');
        if command.len() > 1 && command.starts_with(' ') {
            return Some(Reading {
                level: match written.filed {
                    Some(level) if level <= Level::Warn => level,
                    _ => Level::Debug,
                },
                text: body.to_owned(),
                fields: Vec::new(),
                more: false,
            });
        }
    }

    let rest = head.prefix(body);
    if rest.starts_with("[RATELIMIT] format(") {
        return None;
    }
    if !head.stamped && head.named.is_none() && carries_on(line, body) {
        return Some(head.reading(line.to_owned(), true));
    }
    let more = head.named.is_none() && POSTGRES_MORE.iter().any(|word| rest.starts_with(word));
    // a line that is nothing but its time and level is left as it is
    if rest.is_empty() {
        head.fields.clear();
        return Some(head.reading(body.to_owned(), false));
    }
    let rest = head.access_time(rest);
    let text = head.structured(rest);
    Some(head.reading(text, more))
}

/// the line without the terminal's codes, trailing blanks and carriage
/// returns
pub fn plain(line: &str) -> Cow<'_, str> {
    let line = line.trim_end();
    if !line.bytes().any(|byte| byte == 0x1b || byte == b'\r') {
        return Cow::Borrowed(line);
    }
    let mut text = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut closes = true;
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\r', _) => {}
            // parameters and intermediates, up to the final byte
            ('\u{1b}', Some('[')) => {
                chars.next();
                chars.by_ref().find(|c| ('@'..='~').contains(c));
            }
            // a title or a link, up to a bell or `ESC \`. one that is never
            // closed may be all of the line
            ('\u{1b}', Some(']')) if closes => {
                let mut code = chars.clone();
                closes = loop {
                    match code.next() {
                        Some('\u{7}') => break true,
                        Some('\u{1b}') if code.next_if_eq(&'\\').is_some() => break true,
                        Some(_) => {}
                        None => break false,
                    }
                };
                if closes {
                    chars = code;
                }
            }
            ('\u{1b}', Some('(' | ')')) => {
                chars.next();
                chars.next();
            }
            ('\u{1b}', _) => {}
            _ => text.push(c),
        }
    }
    text.truncate(text.trim_end().len());
    Cow::Owned(text)
}

/// the names loggers give a level, whatever their case
pub const LEVELS: [(&str, Level); 24] = [
    ("error", Level::Error),
    ("erro", Level::Error),
    ("err", Level::Error),
    ("eror", Level::Error),
    ("fatal", Level::Error),
    ("panic", Level::Error),
    ("dpanic", Level::Error),
    ("crit", Level::Error),
    ("critical", Level::Error),
    ("alert", Level::Error),
    ("emerg", Level::Error),
    ("warn", Level::Warn),
    ("warning", Level::Warn),
    ("wrn", Level::Warn),
    ("info", Level::Info),
    ("information", Level::Info),
    ("inf", Level::Info),
    ("notice", Level::Info),
    ("debug", Level::Debug),
    ("debu", Level::Debug),
    ("dbg", Level::Debug),
    ("trace", Level::Debug),
    ("trac", Level::Debug),
    ("trc", Level::Debug),
];

fn level_named(word: &str) -> Option<Level> {
    LEVELS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(word))
        .map(|(_, level)| *level)
}

/// how postgres begins the lines that carry on the one it just logged
const POSTGRES_MORE: [&str; 5] = ["DETAIL:", "HINT:", "STATEMENT:", "CONTEXT:", "QUERY:"];

/// whether a line with no time or level of its own carries on the one
/// before it: part of a stack trace, or of a value printed over several
/// lines
fn carries_on(line: &str, body: &str) -> bool {
    if line.starts_with("  ") || line.starts_with('\t') {
        return true;
    }
    if body.starts_with("Caused by:") || POSTGRES_MORE.iter().any(|word| body.starts_with(word)) {
        return true;
    }
    if let Some(place) = body.strip_prefix("at ") {
        // `at Foo.bar(Foo.java:7)` or `at src/main.rs:7`, not `at least` or
        // `at 10:30`
        return place.contains('(')
            || place
                .split_once(':')
                .is_some_and(|(file, line)| file.contains(['.', '/']) && starts_with_digit(line));
    }
    body.len() <= 3 && body.bytes().all(|byte| b"}]),;".contains(&byte))
}

fn starts_with_digit(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
}

struct Head<'a> {
    written: Written<'a>,
    /// whether the line has a time of its own
    stamped: bool,
    /// the level the line names, and the word it names it with
    named: Option<(Level, String)>,
    fields: Vec<(String, String)>,
}

impl Head<'_> {
    /// the level the row shows. the journal files what a program prints at
    /// info whatever it says, so the line's own word stands in for that, but
    /// not for a warning or worse
    fn level(&self) -> Level {
        match (self.written.filed, &self.named) {
            (Some(filed @ (Level::Error | Level::Warn)), _) => filed,
            (_, Some((named, _))) => *named,
            (Some(filed), None) => filed,
            (None, None) => Level::Info,
        }
    }

    fn reading(mut self, text: String, more: bool) -> Reading {
        let level = self.level();
        // the line's word for a level the row does not show
        if let Some((named, word)) = self.named.take()
            && named != level
            && !self.fields.iter().any(|(key, _)| key == "level")
        {
            self.field("level", &word);
        }
        Reading {
            level,
            text,
            fields: self.fields,
            more,
        }
    }

    fn field(&mut self, key: &str, value: &str) {
        let value = value.trim();
        if !value.is_empty() {
            self.fields.push((key.to_owned(), value.to_owned()));
        }
    }

    fn name(&mut self, level: Level, word: &str) {
        self.named.get_or_insert_with(|| (level, word.to_owned()));
    }

    /// takes note of the line's own time, which is dropped where it repeats
    /// the row's and kept as a field where it does not: a line can be shipped
    /// long after it was written
    fn stamp(&mut self, clock: Clock, written: &str) {
        self.stamped = true;
        if !clock.is(self.written.at) {
            self.field("time", written);
        }
    }

    /// takes the time, the level and what loggers put beside them off the
    /// front of a line; what is left is the message
    fn prefix<'t>(&mut self, body: &'t str) -> &'t str {
        let mut rest = body;
        if let Some((container, after)) = container(rest) {
            self.field("container", container);
            rest = after;
        }
        if let Some((level, digit, after)) = kernel_priority(rest) {
            self.name(level, digit);
            rest = after;
        } else if let Some(after) = self.klog(rest) {
            return after;
        }
        let time = self.time(rest);
        if let Some(after) = time {
            rest = after;
            if let Some(after) = self.columns(rest) {
                return after;
            }
            rest = rest.trim_start_matches([' ', '\t', '|']);
            if let Some(after) = self.sender(rest) {
                rest = after;
            }
            // a request's id, all dashes where there is none
            if let Some((id, after)) = bracketed(rest)
                && id.len() == 8
                && id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
                && level_token(after).is_some()
            {
                self.field("request", id.trim_matches('-'));
                rest = after;
            }
        }
        // postgres puts its process before the level
        if let Some((pid, after)) = bracketed(rest)
            && !pid.is_empty()
            && pid.bytes().all(|b| b.is_ascii_digit())
            && (level_token(after).is_some()
                || POSTGRES_MORE.iter().any(|word| after.starts_with(word)))
        {
            self.field("pid", pid);
            rest = after;
        }
        let mut leveled = self.named.is_some();
        while let Some((level, word, after)) = level_token(rest) {
            // a second word for the level is dropped only as a repeat
            if let Some((named, _)) = &self.named
                && (*named != level
                    || !rest
                        .strip_prefix(word)
                        .is_some_and(|rest| rest.starts_with(':')))
            {
                break;
            }
            self.name(level, word);
            leveled = true;
            if after.len() == rest.len() {
                break;
            }
            rest = after;
        }
        if leveled && self.stamped {
            rest = self.origin(rest);
        }
        rest
    }

    /// the line's own time, bare or in brackets that may hold the level and
    /// the target too
    fn time<'t>(&mut self, rest: &'t str) -> Option<&'t str> {
        let Some(inside) = rest.strip_prefix('[') else {
            let Stamp { clock, len } = stamp::leading(rest)?;
            self.stamp(clock, &rest[..len]);
            return Some(rest[len..].trim_start_matches([' ', '\t']));
        };
        let Stamp { clock, len } = stamp::leading(inside)?;
        let (others, after) = inside[len..].split_once(']')?;
        let others = others.trim();
        if !others.is_empty() {
            let (level, word, target) = level_token(others)?;
            self.name(level, word);
            self.stamp(clock, &inside[..len]);
            self.field("target", target);
        } else {
            self.stamp(clock, &inside[..len]);
        }
        Some(after.trim_start())
    }

    /// `|INFO    |Component     |7  |message`, after the time
    fn columns<'t>(&mut self, rest: &'t str) -> Option<&'t str> {
        let mut columns = rest.strip_prefix('|')?.splitn(4, '|');
        let (level, component) = (columns.next()?.trim(), columns.next()?);
        let (channel, message) = (columns.next()?, columns.next()?);
        self.name(level_named(level)?, level);
        self.field("component", component);
        self.field("channel", channel);
        Some(message.trim_start())
    }

    /// `host process[pid]: `, as syslog writes after the time; the host is
    /// kept only where it is not the row's machine
    fn sender<'t>(&mut self, rest: &'t str) -> Option<&'t str> {
        let (host, after) = rest.split_once(' ')?;
        let end = after.find(": ")?;
        let sender = &after[..end];
        // some name their subsystem after the pid, `kernel[0] (disk)`
        let open = sender.find('[')?;
        let (pid, _) = sender[open + 1..].split_once(']')?;
        if pid.is_empty()
            || !pid.bytes().all(|b| b.is_ascii_digit())
            || sender.len() > 96
            || host.contains([':', '[', '='])
        {
            return None;
        }
        let label = host.split('.').next().unwrap_or(host);
        if !label.eq_ignore_ascii_case(self.written.machine) {
            self.field("host", host);
        }
        self.field("process", &sender[..open]);
        self.field("pid", pid);
        self.field(
            "subsystem",
            sender[open + pid.len() + 2..]
                .trim()
                .trim_matches(['(', ')']),
        );
        Some(after[end + 2..].trim_start())
    }

    /// `E1225 15:02:18.123456   4121 proxier.go:12] message`
    fn klog<'t>(&mut self, rest: &'t str) -> Option<&'t str> {
        let level = match rest.as_bytes().first()? {
            b'E' | b'F' => Level::Error,
            b'W' => Level::Warn,
            b'I' => Level::Info,
            _ => return None,
        };
        let (day, after) = rest.get(1..)?.split_once(' ')?;
        if day.len() != 4 || !day.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let Stamp { clock, len } = stamp::leading(after)?;
        let (origin, message) = after[len..].split_once("] ")?;
        let (pid, source) = origin.trim().split_once(' ')?;
        self.name(level, &rest[..1]);
        self.stamp(clock, &rest[..6 + len]);
        self.field("pid", pid);
        self.field("source", source);
        Some(message.trim_start())
    }

    /// what a logger puts between the level and the message: `[file.go:7]`,
    /// `crate::module:`, or spring's `7 --- [app] [thread] logger : `
    fn origin<'t>(&mut self, rest: &'t str) -> &'t str {
        if let Some((source, after)) = bracketed(rest)
            && let Some((file, line)) = source.rsplit_once(':')
            && file.contains('.')
            && !file.contains(' ')
            && !line.is_empty()
            && line.bytes().all(|b| b.is_ascii_digit())
        {
            self.field("source", source);
            return after;
        }
        if starts_with_digit(rest)
            && let Some((pid, after)) = rest.split_once(" --- ")
            && pid.bytes().all(|b| b.is_ascii_digit())
            && let Some((origin, message)) = after.split_once(" : ")
        {
            self.field("pid", pid);
            let mut origin = origin.trim();
            let mut groups = Vec::new();
            while let Some((group, after)) = bracketed(origin) {
                groups.push(group);
                origin = after;
            }
            if let Some(thread) = groups.pop() {
                for app in groups {
                    self.field("app", app);
                }
                self.field("thread", thread);
            }
            self.field("logger", origin);
            return message.trim_start();
        }
        if let Some((target, after)) = rest.split_once(": ")
            && target.contains("::")
            && target
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':')
        {
            self.field("target", target);
            return after.trim_start();
        }
        rest
    }

    /// a web server's `[25/Dec/2026:15:02:18 +0000]`, dropped from within the
    /// line where it repeats the row's time
    fn access_time<'t>(&self, rest: &'t str) -> Cow<'t, str> {
        let bytes = rest.as_bytes();
        for (at, _) in rest.match_indices('[').take_while(|(at, _)| *at < 120) {
            if bytes.get(at + 3) == Some(&b'/')
                && let Some((clock, len)) = stamp::access(&rest[at + 1..])
                && clock.is(self.written.at)
            {
                let after = rest[at + 1 + len..].trim_start_matches(']').trim_start();
                return Cow::Owned(format!("{}{after}", &rest[..at]));
            }
        }
        Cow::Borrowed(rest)
    }

    /// the message of a line written as logfmt, or of one that ends in
    /// `key=value` pairs, the rest among the fields
    fn structured(&mut self, rest: Cow<str>) -> String {
        if !rest.contains('=') {
            return rest.into_owned();
        }
        if let Some(found) = pairs::all(&rest) {
            // pairs alone make a log line only with a level or a message
            // among them: `dev=disk1 result=0` is just text
            if let Some(text) = self.message(found) {
                return text;
            }
        } else if self.named.is_some()
            && let Some((message, found)) = pairs::trailing(&rest)
        {
            let message = message.to_owned();
            for (key, value) in found {
                self.field(&key, &value);
            }
            return message;
        }
        rest.into_owned()
    }

    /// the message among a structured line's fields, the others kept. none,
    /// and nothing kept, for one without a message
    fn message(&mut self, found: Vec<(String, String)>) -> Option<String> {
        let place = |keys: &[&str]| {
            keys.iter().find_map(|key| {
                found
                    .iter()
                    .position(|(name, value)| name == key && !value.trim().is_empty())
            })
        };
        let level = found
            .iter()
            .position(|(key, value)| is_level_key(key) && structured_level(value).is_some());
        if let Some(at) = level {
            self.name(structured_level(&found[at].1)?, &found[at].1);
        }
        let text = place(&["msg", "message", "fields.message"]).or_else(|| {
            self.named.as_ref()?;
            place(&["error", "err", "error.message", "fields.error"])
        })?;
        // a line another program passed on names two: the worse one stands,
        // and the other is kept
        if let Some(at) = level
            && let Some(own) = level_named(&found[at].1)
            && let Some((named, word)) = &mut self.named
            && own != *named
        {
            let mut other = found[at].1.clone();
            if own < *named {
                *named = own;
                std::mem::swap(word, &mut other);
            }
            self.field("level", &other);
        }
        let mut message = String::new();
        for (at, (key, value)) in found.into_iter().enumerate() {
            if at == text {
                message = value.trim_end().to_owned();
            } else if Some(at) == level {
                // the row shows it, or [Head::reading] keeps it
            } else if is_time_key(&key)
                && let Some(clock) = stamp::whole(&value)
            {
                self.stamped = true;
                if !clock.is(self.written.at) {
                    self.field(&key, &value);
                }
            } else {
                self.field(&key, &value);
            }
        }
        Some(message)
    }
}

fn is_level_key(key: &str) -> bool {
    matches!(
        key,
        "level" | "lvl" | "severity" | "levelname" | "loglevel" | "log.level"
    )
}

fn is_time_key(key: &str) -> bool {
    matches!(
        key,
        "time" | "ts" | "timestamp" | "@timestamp" | "t" | "datetime" | "asctime"
    )
}

/// a level by its name, or by the number pino and bunyan give it
pub fn structured_level(value: &str) -> Option<Level> {
    level_named(value).or(match value {
        "10" | "20" => Some(Level::Debug),
        "30" => Some(Level::Info),
        "40" => Some(Level::Warn),
        "50" | "60" => Some(Level::Error),
        _ => None,
    })
}

fn bracketed(text: &str) -> Option<(&str, &str)> {
    let (inside, after) = text.strip_prefix('[')?.split_once(']')?;
    Some((inside.trim(), after.trim_start()))
}

/// the container compose puts before its lines, `web-1  | `
fn container(text: &str) -> Option<(&str, &str)> {
    let (name, after) = text.split_once('|')?;
    let name = name.strip_suffix(' ')?.trim_end();
    let (service, index) = name.rsplit_once('-')?;
    (!service.is_empty()
        && !index.is_empty()
        && index.bytes().all(|b| b.is_ascii_digit())
        && service
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)))
    .then(|| (name, after.trim_start()))
}

/// the kernel's `<3>`, a syslog priority below its facility
fn kernel_priority(text: &str) -> Option<(Level, &str, &str)> {
    let after = text.strip_prefix('<')?;
    let level = match after.as_bytes().first()? {
        b'0'..=b'3' => Level::Error,
        b'4' => Level::Warn,
        b'5' | b'6' => Level::Info,
        b'7' => Level::Debug,
        _ => return None,
    };
    let rest = after[1..].strip_prefix('>')?;
    Some((level, &after[..1], rest.trim_start()))
}

/// the level a text begins with, the word it uses, and what follows:
/// `WARN `, `[warn ]`, `<warn>`, `ERROR:`, `warning: `. a lowercase word needs
/// its colon, as it is otherwise a word of the message
fn level_token(text: &str) -> Option<(Level, &str, &str)> {
    let close = match text.as_bytes().first()? {
        b'[' => Some(']'),
        b'<' => Some('>'),
        _ => None,
    };
    if let Some(close) = close {
        let (inside, after) = text[1..].split_once(close)?;
        let word = inside.trim();
        let level = level_named(word)?;
        return Some((level, word, after.trim_start_matches(':').trim_start()));
    }
    let end = text
        .bytes()
        .position(|b| !b.is_ascii_alphabetic())
        .unwrap_or(text.len());
    let (word, after) = text.split_at(end);
    let colon = after == ":" || after.starts_with(": ") || after.starts_with(":\t");
    // postgres
    if word == "LOG" && colon {
        return Some((Level::Info, word, after[1..].trim_start()));
    }
    let level = level_named(word)?;
    let loud = word.bytes().all(|b| b.is_ascii_uppercase());
    // a go program's last words begin with it, and read as one with it
    if word == "panic" && colon {
        return Some((level, word, text));
    }
    if colon {
        return Some((level, word, after[1..].trim_start()));
    }
    let apart = after.is_empty() || after.starts_with([' ', '\t']);
    (loud && apart).then(|| (level, word, after.trim_start()))
}
