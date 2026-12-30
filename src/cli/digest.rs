//! `phoebe digest`: what a stretch of log says, by pattern, and which of it
//! is new. twenty thousand lines are a page of it

use std::{cmp::Reverse, collections::BTreeMap, time::Duration};

use clap::Args;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::{
    Common, count, cut,
    lines::{Filters, Found, find, letter, one_unit, records, source_of, wrote},
    suggest::Suggested,
    table,
    template::Template,
    what::What,
    when::{Clock, When},
};
use crate::web::{
    query::{Order, Refusal},
    source::Source,
    wire::{Hostname, Level, LogLine, Ms},
};

/// how much of each stretch is read at the most
const LINES: usize = 50_000;
const PATIENCE: Duration = Duration::from_secs(20);
const PATTERNS: usize = 30;
/// the characters shown of a pattern
const WIDTH: usize = 300;
const HOUR: i64 = 3_600_000;

#[derive(Args, Clone, Debug)]
pub struct Ask {
    /// MACHINE, NAME or MACHINE/NAME, where NAME is a service, a unit or a
    /// log file; the whole fleet unless given
    pub what: Option<String>,

    #[command(flatten)]
    pub filters: Filters,

    /// Where it starts: 15m (ago), 14:30, "2026-12-29 14:30" or
    /// 2026-12-29T14:30:05-03:00; an hour before its end unless given
    #[arg(long, value_name = "TIME")]
    pub since: Option<When>,

    /// Where it ends; now unless given
    #[arg(long, value_name = "TIME")]
    pub until: Option<When>,

    /// How many patterns to show
    #[arg(short, value_name = "PATTERNS", default_value_t = PATTERNS)]
    pub n: usize,

    #[command(flatten)]
    pub common: Common,
}

#[derive(Clone, Debug, Serialize)]
pub struct Answer {
    pub at: Ms,
    /// the node it was read from
    pub node: Hostname,
    pub what: String,
    /// the one asked about, and the one unit whose patterns these are when it
    /// was asked for by name: the text does not repeat them
    pub machine: Option<Hostname>,
    pub unit: Option<String>,
    /// every line between these was read
    pub from: Ms,
    pub to: Ms,
    pub lines: usize,
    /// a record is a line with those that carry it on
    pub records: Records,
    /// the most severe first, then the new ones, then the most frequent
    pub patterns: Vec<Pattern>,
    pub left_out: LeftOut,
    /// why it starts later than was asked
    pub stopped: Option<String>,
    /// the command for what it did not read, when there may be some
    pub rest: Option<String>,
    /// why no pattern has a `before`
    pub uncompared: Option<String>,
    /// how many lines there were at all in the last 24 hours, when there are
    /// none here
    pub wrote: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Records {
    pub error: usize,
    pub warn: usize,
    pub info: usize,
    pub debug: usize,
}

/// records that differ in no more than their values
#[derive(Clone, Debug, Serialize)]
pub struct Pattern {
    pub machine: Hostname,
    pub unit: String,
    pub level: Level,
    pub count: usize,
    /// how many there were in the stretch of the same length just before
    pub before: Option<usize>,
    pub first: Ms,
    pub last: Ms,
    pub pattern: String,
    /// the newest of them
    pub example: LogLine,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct LeftOut {
    pub patterns: usize,
    pub records: usize,
}

pub async fn ask(source: &Source, ask: &Ask, zone: &TimeZone) -> Result<Answer, Refusal> {
    within(source, ask, zone, LINES).await
}

pub async fn within(
    source: &Source,
    ask: &Ask,
    zone: &TimeZone,
    most: usize,
) -> Result<Answer, Refusal> {
    let registry = source.registry();
    let what = What::read(ask.what.as_deref(), registry)?;
    let query = ask.filters.query(&what, registry)?;
    let at = source.now();
    let clock = Clock::new(zone, at);
    let (since, until) = clock.window(ask.since.as_ref(), ask.until.as_ref())?;
    let to = until.map_or(at, |until| until.min(at));
    let from = since.unwrap_or(Ms(to.0 - HOUR));
    let earlier = Ms(from.0 - (to.0 - from.0));

    let read = |from, to| {
        find(
            source,
            &query,
            (Some(from), to),
            Order::Newest,
            most,
            PATIENCE,
        )
    };
    let (now, before) = tokio::join!(read(from, until), read(earlier, Some(from)));
    let now = now?;
    let stopped = short(&now, from, most);
    let uncompared = match (&stopped, &before) {
        (Some(_), _) => Some("this was not read whole".to_owned()),
        (None, Err(refusal)) => Some(format!("what was before it was not read: {refusal}")),
        (None, Ok(before)) => short(before, earlier, most)
            .map(|reason| format!("what was before it was not read whole: {reason}")),
    };
    let known = match (&uncompared, before) {
        (None, Ok(before)) => Some(counts(before.lines)),
        _ => None,
    };

    let from = now.reached;
    let rest = now.more.then(|| {
        let since = since.map(|since| clock.exact(since));
        let command = Suggested::new("digest", &ask.common);
        let command = match &ask.what {
            Some(what) => command.word(what),
            None => command,
        };
        ask.filters
            .on(command)
            .flag("--since", since.as_deref())
            .flag("--until", Some(&clock.exact(Ms(from.0 + 1))))
            .to_string()
    });
    let mut lines = now.lines;
    lines.reverse();
    let mut patterns = patterns(&lines, known.as_ref());
    let mut records = Records::default();
    for Pattern { level, count, .. } in &patterns {
        *match level {
            Level::Error => &mut records.error,
            Level::Warn => &mut records.warn,
            Level::Info => &mut records.info,
            Level::Debug => &mut records.debug,
        } += count;
    }
    let left_out = patterns.split_off(patterns.len().min(ask.n));
    Ok(Answer {
        at,
        node: source.node().clone(),
        what: what.to_string(),
        unit: one_unit(&what, &lines),
        machine: what.machine.clone(),
        from,
        to,
        lines: lines.len(),
        records,
        patterns,
        left_out: LeftOut {
            patterns: left_out.len(),
            records: left_out.iter().map(|pattern| pattern.count).sum(),
        },
        stopped,
        rest,
        uncompared,
        wrote: match lines.is_empty() {
            true => wrote(source, &what, &query).await?,
            false => None,
        },
    })
}

/// why `found` does not go back to `from`, none when it does
fn short(found: &Found, from: Ms, most: usize) -> Option<String> {
    match &found.stopped {
        Some(reason) => Some(reason.clone()),
        None if found.more => Some(format!("{most} lines were read")),
        None => (found.reached > from).then(|| "no older logs are kept".to_owned()),
    }
}

/// what tells one pattern from another
type Kind = (Hostname, String, Level, String);

fn kind(line: &LogLine) -> (Kind, Template) {
    let template = Template::read(&line.text, &line.fields);
    let (machine, unit) = (line.machine.clone(), line.unit.clone());
    ((machine, unit, line.level, template.kind()), template)
}

fn counts(mut lines: Vec<LogLine>) -> BTreeMap<Kind, usize> {
    lines.reverse();
    let mut counts = BTreeMap::new();
    for record in records(&lines) {
        *counts.entry(kind(record.line).0).or_default() += 1;
    }
    counts
}

/// the patterns of `lines`, the oldest first, in the order they are shown, and
/// how often each was among the lines `before`
fn patterns(lines: &[LogLine], before: Option<&BTreeMap<Kind, usize>>) -> Vec<Pattern> {
    let mut found: BTreeMap<Kind, (Template, Pattern)> = BTreeMap::new();
    for record in records(lines) {
        let line = record.line;
        let (kind, template) = kind(line);
        match found.get_mut(&kind) {
            Some((known, pattern)) => {
                known.learn(template);
                pattern.count += 1;
                pattern.last = line.at;
                pattern.example = line.clone();
            }
            None => {
                let pattern = Pattern {
                    machine: line.machine.clone(),
                    unit: line.unit.clone(),
                    level: line.level,
                    count: 1,
                    before: before.map(|counts| counts.get(&kind).copied().unwrap_or(0)),
                    first: line.at,
                    last: line.at,
                    pattern: String::new(),
                    example: line.clone(),
                };
                found.insert(kind, (template, pattern));
            }
        }
    }
    let mut patterns: Vec<Pattern> = found
        .into_values()
        .map(|(template, pattern)| Pattern {
            pattern: template.pattern(),
            ..pattern
        })
        .collect();
    patterns.sort_by(|a, b| {
        let shown = |pattern: &Pattern| {
            let known = pattern.before != Some(0);
            (pattern.level, known, Reverse(pattern.count), pattern.first)
        };
        let from = |pattern: &Pattern| (pattern.machine.clone(), pattern.unit.clone());
        (shown(a), from(a), &a.pattern).cmp(&(shown(b), from(b), &b.pattern))
    });
    patterns
}

impl super::Answer for Answer {
    fn text(&self, zone: &TimeZone) -> String {
        let clock = Clock::new(zone, self.at);
        let Records {
            error,
            warn,
            info,
            debug,
        } = self.records;
        let mut text = format!(
            "{} from {}: {}, seen from {}\n",
            self.what,
            clock.stretch(self.from, self.to),
            count(self.lines, "line"),
            self.node,
        );
        if let Some(wrote) = self.wrote {
            let wrote = count(wrote as usize, "line");
            text.push_str(&format!("in the last 24 h it wrote {wrote}\n"));
        }
        if self.lines > 0 {
            text.push_str(&format!(
                "{}, {error} E {warn} W {info} I {debug} D, in {}\n",
                count(error + warn + info + debug, "record"),
                count(self.patterns.len() + self.left_out.patterns, "pattern"),
            ));
        }
        if let Some(reason) = &self.stopped {
            text.push_str(&format!("it looked no further: {reason}\n"));
        }
        if let Some(rest) = &self.rest {
            text.push_str(&format!("the rest: {rest}\n"));
        }
        if self.lines == 0 {
            return text;
        }
        if let Some(reason) = &self.uncompared {
            text.push_str(&format!("nothing is known to be new: {reason}\n"));
        }
        text.push_str(&self.table(&clock));
        let LeftOut { patterns, records } = self.left_out;
        if patterns > 0 {
            text.push_str(&format!(
                "{} more, of {}; -n {} shows them all\n",
                count(patterns, "pattern"),
                count(records, "record"),
                self.patterns.len() + patterns,
            ));
        }
        text
    }
}

impl Answer {
    fn table(&self, clock: &Clock) -> String {
        let compared = self.uncompared.is_none();
        let sources = self.unit.is_none();
        let row = |[count, before, level, source, first, last, pattern]: [String; 7]| {
            let mut row = vec![count];
            row.extend(compared.then_some(before));
            row.push(level);
            row.extend(sources.then_some(source));
            row.extend([first, last, pattern]);
            row
        };
        let head = ["count", "before", "", "source", "first", "last", "pattern"];
        let mut rows = vec![row(head.map(str::to_owned))];
        rows.extend(self.patterns.iter().map(|pattern| {
            let (machine, unit) = (self.machine.as_ref(), self.unit.as_deref());
            let one_line = pattern.pattern.replace(['\n', '\r', '\t'], " ");
            row([
                pattern.count.to_string(),
                match pattern.before {
                    Some(0) => "new".to_owned(),
                    before => before.map(|n| n.to_string()).unwrap_or_default(),
                },
                letter(pattern.level).to_string(),
                source_of(&pattern.example, machine, unit),
                clock.near(pattern.first),
                clock.near(pattern.last),
                cut(&one_line, WIDTH),
            ])
        }));
        table(&rows, if compared { &[0, 1] } else { &[0] })
    }
}
