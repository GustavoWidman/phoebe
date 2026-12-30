//! `phoebe logs`: the lines themselves, as many as are worth reading

use std::{collections::HashSet, ops::ControlFlow, time::Duration};

use clap::Args;
use futures_util::StreamExt;
use jiff::tz::TimeZone;
use serde::Serialize;

use super::{
    Common, count, cut, line_of_json,
    lines::{Filters, Found, PATIENCE, Record, find, letter, records, source_of},
    plain,
    suggest::Suggested,
    what::What,
    when::{Clock, Length, When},
};
use crate::web::{
    query::{LogTailQuery, Order, Refusal},
    source::Source,
    wire::{Hostname, LogEvent, LogLine, Ms},
};

const LINES: usize = 100;
/// the characters shown of a line
const WIDTH: usize = 400;
/// how long a store may take to answer the goodbye of a tail
const GOODBYE: Duration = Duration::from_millis(500);

#[derive(Args, Clone, Debug)]
pub struct Ask {
    /// MACHINE, NAME or MACHINE/NAME, where NAME is a service, a unit or a
    /// log file; the whole fleet unless given
    pub what: Option<String>,

    #[command(flatten)]
    pub filters: Filters,

    /// Only lines from this moment on: 15m (ago), 14:30, "2026-12-29 14:30"
    /// or 2026-12-29T14:30:05-03:00
    #[arg(long, value_name = "TIME")]
    pub since: Option<When>,

    /// Only lines from before this moment
    #[arg(long, value_name = "TIME")]
    pub until: Option<When>,

    /// The lines on both sides of this moment
    #[arg(long, value_name = "TIME", conflicts_with_all = ["since", "until", "follow"])]
    pub around: Option<When>,

    /// How many lines, the newest there are
    #[arg(short, value_name = "LINES", default_value_t = LINES)]
    pub n: usize,

    /// Go on with the lines that arrive, as they do
    #[arg(short, long, conflicts_with = "until")]
    pub follow: bool,

    /// How long to follow
    #[arg(long = "for", value_name = "LENGTH", requires = "follow")]
    pub length: Option<Length>,

    /// Print lines whole, however long
    #[arg(long)]
    pub full: bool,

    #[command(flatten)]
    pub common: Common,
}

#[derive(Clone, Debug, Serialize)]
pub struct Answer {
    pub at: Ms,
    /// the node it was read from
    pub node: Hostname,
    pub what: String,
    /// the one asked about, and the one unit whose lines these are when it was
    /// asked for by name: the text does not repeat them
    pub machine: Option<Hostname>,
    pub unit: Option<String>,
    /// no line between these is missing
    pub from: Ms,
    pub to: Ms,
    /// the moment they are around, when one was asked about
    pub around: Option<Ms>,
    /// the oldest first
    pub lines: Vec<LogLine>,
    /// why it looked no further than it did, when that was not for having
    /// found enough
    pub stopped: Option<String>,
    /// the command for the lines that were left out, when there may be some
    pub rest: Option<String>,
    /// how many lines there were at all in the last 24 hours, when none of
    /// them are here
    pub wrote: Option<u64>,
    #[serde(skip)]
    pub full: bool,
}

pub async fn ask(source: &Source, ask: &Ask, zone: &TimeZone) -> Result<Answer, Refusal> {
    within(source, ask, zone, PATIENCE).await
}

pub async fn within(
    source: &Source,
    ask: &Ask,
    zone: &TimeZone,
    patience: Duration,
) -> Result<Answer, Refusal> {
    let registry = source.registry();
    let what = What::read(ask.what.as_deref(), registry)?;
    let query = ask.filters.query(&what, registry)?;
    let at = source.now();
    let clock = Clock::new(zone, at);
    let around = match &ask.around {
        None => None,
        Some(when) => clock.window(Some(when), None)?.0,
    };
    let mut answer = Answer {
        at,
        node: source.node().clone(),
        what: what.to_string(),
        machine: what.machine.clone(),
        unit: None,
        from: at,
        to: at,
        around,
        lines: Vec::new(),
        stopped: None,
        rest: None,
        wrote: None,
        full: ask.full,
    };
    match around {
        None => {
            let (since, until) = clock.window(ask.since.as_ref(), ask.until.as_ref())?;
            let time = (since, until);
            let mut found = find(source, &query, time, Order::Newest, ask.n, patience).await?;
            if !found.more && since.is_some_and(|since| since < found.reached) {
                found.stopped = Some("no older logs are kept".into());
            }
            answer.rest = found.more.then(|| ask.older(&clock, since, &found));
            answer.from = found.reached;
            answer.to = until.map_or(at, |until| until.min(at));
            answer.stopped = found.stopped;
            found.lines.reverse();
            answer.lines = found.lines;
        }
        Some(moment) => {
            let half = ask.n / 2;
            let (back, ahead) = tokio::try_join!(
                find(
                    source,
                    &query,
                    (None, around),
                    Order::Newest,
                    half,
                    patience
                ),
                find(
                    source,
                    &query,
                    (around, None),
                    Order::Oldest,
                    ask.n - half,
                    patience
                ),
            )?;
            answer.rest = (back.more || ahead.more).then(|| ask.wider(&clock, moment));
            answer.from = back.reached;
            answer.to = ahead.reached.min(at);
            answer.stopped = back.stopped.or(ahead.stopped);
            answer.lines = back.lines;
            answer.lines.reverse();
            answer.lines.extend(ahead.lines);
        }
    }
    if let (Some(_), Some(_), Some(first)) = (&what.name, &what.machine, answer.lines.first())
        && answer.lines.iter().all(|line| line.unit == first.unit)
    {
        answer.unit = Some(first.unit.clone());
    }
    if answer.lines.is_empty()
        && let Ok(sources) = source.log_sources().await
    {
        match what.unheard(registry, &sources) {
            // it may yet write its first line
            Err(refusal) if ask.follow => log::warn!("{refusal}"),
            heard => heard?,
        }
        let own = sources
            .iter()
            .filter(|source| what.holds(source, &query.unit.only));
        answer.wrote = Some(own.map(|source| source.lines).sum());
    }
    Ok(answer)
}

impl Ask {
    /// the command that asks for the same lines, but for how many and when
    fn again(&self) -> Suggested {
        let command = Suggested::new("logs", &self.common);
        let command = match &self.what {
            Some(what) => command.word(what),
            None => command,
        };
        self.filters.on(command).switch("--full", self.full)
    }

    /// the command for the lines before those found. it repeats the ones of
    /// the moment these end in, as there may be more of that moment
    fn older(&self, clock: &Clock, since: Option<Ms>, found: &Found) -> String {
        let until = clock.exact(Ms(found.reached.0 + 1));
        let same = found.lines.iter().all(|line| line.at == found.reached);
        let n = match self.n {
            0 => LINES,
            n if same && found.lines.len() == n => 2 * n,
            n => n,
        };
        self.again()
            .flag("--since", since.map(|since| clock.exact(since)).as_deref())
            .flag("--until", Some(&until))
            .flag("-n", (n != LINES).then(|| n.to_string()).as_deref())
            .to_string()
    }

    fn wider(&self, clock: &Clock, around: Ms) -> String {
        self.again()
            .flag("--around", Some(&clock.exact(around)))
            .flag("-n", Some(&(2 * self.n).max(LINES).to_string()))
            .to_string()
    }
}

impl super::Answer for Answer {
    fn text(&self, zone: &TimeZone) -> String {
        let clock = Clock::new(zone, self.at);
        let lines = count(self.lines.len(), "line");
        let lines = match (self.around, &self.rest) {
            (Some(around), _) => format!("{lines} around {}", clock.time(around)),
            (None, Some(_)) if !self.lines.is_empty() => format!("the newest {lines}"),
            _ => lines,
        };
        let mut text = format!(
            "{} from {}: {lines}, seen from {}\n",
            self.what,
            clock.stretch(self.from, self.to),
            self.node,
        );
        let mut writer = Writer::new(self, &clock);
        text.push_str(&writer.write(&self.lines));
        if let Some(wrote) = self.wrote {
            text.push_str(&format!(
                "in the last 24 h it wrote {}\n",
                count(wrote as usize, "line")
            ));
        }
        if writer.cut > 0 {
            let cut = count(writer.cut, "line");
            text.push_str(&format!(
                "{cut} cut at {WIDTH} characters; --full prints them whole\n"
            ));
        }
        if let Some(reason) = &self.stopped {
            text.push_str(&format!("it looked no further: {reason}\n"));
        }
        if let Some(rest) = &self.rest {
            let which = match self.around {
                Some(_) => "more",
                None => "older",
            };
            text.push_str(&format!("{which} lines: {rest}\n"));
        }
        text
    }
}

/// writes lines out, each day told where it begins
struct Writer<'a> {
    answer: &'a Answer,
    clock: &'a Clock,
    day: String,
    /// how many lines it did not write whole
    cut: usize,
}

impl<'a> Writer<'a> {
    fn new(answer: &'a Answer, clock: &'a Clock) -> Self {
        Self {
            answer,
            clock,
            day: clock.day(answer.from),
            cut: 0,
        }
    }

    fn write(&mut self, lines: &[LogLine]) -> String {
        let mut text = String::new();
        for repeats in records(lines).chunk_by(says_the_same) {
            let (first, last) = (&repeats[0], &repeats[repeats.len() - 1]);
            let day = self.clock.day(first.line.at);
            if day != self.day {
                text.push_str(&format!("{day}\n"));
                self.day = day;
            }
            let (machine, unit) = (&self.answer.machine, &self.answer.unit);
            let source = source_of(first.line, machine.as_ref(), unit.as_deref());
            text.push_str(&format!(
                "{} {} {source}{}{}",
                self.clock.time(first.line.at),
                letter(first.line.level),
                if source.is_empty() { "" } else { "  " },
                self.said(first.line),
            ));
            if repeats.len() > 1 {
                let until = match self.clock.day(last.line.at) == self.day {
                    true => self.clock.time(last.line.at),
                    false => self.clock.moment(last.line.at),
                };
                text.push_str(&format!("  (x{} until {until})", repeats.len()));
            }
            text.push('\n');
            for line in &first.more {
                text.push_str(&format!("  {}\n", self.said(line)));
            }
        }
        text
    }

    /// what a line says, on as many lines as it does
    fn said(&mut self, line: &LogLine) -> String {
        let fields = line.fields.iter().map(|(name, value)| {
            match value.is_empty() || value.contains(char::is_whitespace) {
                true => format!("{name}={value:?}"),
                false => format!("{name}={value}"),
            }
        });
        let fields = fields.collect::<Vec<_>>().join(" ");
        let said = match (line.text.as_str(), fields.as_str()) {
            (text, "") => text.to_owned(),
            ("", fields) => fields.to_owned(),
            (text, fields) => format!("{text}  {fields}"),
        };
        let shown = match self.answer.full {
            true => said,
            false => {
                let shown = cut(&said, WIDTH);
                self.cut += usize::from(shown != said);
                shown
            }
        };
        shown.replace('\n', "\n  ")
    }
}

fn says_the_same(a: &Record, b: &Record) -> bool {
    let from = |record: &Record| (record.line.machine.clone(), record.line.unit.clone());
    let said = |record: &Record| -> Vec<_> {
        let lines = std::iter::once(&record.line).chain(&record.more);
        lines
            .map(|line| (line.level, line.text.clone(), line.fields.clone()))
            .collect()
    };
    from(a) == from(b) && said(a) == said(b)
}

/// hands `out` the lines there are, then those that arrive, until the time
/// asked for is over, the reader has seen enough or is interrupted
pub async fn follow(
    source: &Source,
    ask: &Ask,
    zone: &TimeZone,
    mut out: impl FnMut(&str) -> Result<ControlFlow<()>, Refusal>,
) -> Result<(), Refusal> {
    let what = What::read(ask.what.as_deref(), source.registry())?;
    // before the page is read, so that nothing written after it is missed
    let query = LogTailQuery {
        lines: ask.filters.query(&what, source.registry())?,
        after: None,
    };
    let mut tail = source.tail(&query).await?;
    let answer = self::ask(source, ask, zone).await?;
    let clock = Clock::new(zone, answer.at);
    let mut writer = Writer::new(&answer, &clock);
    // the lines there are leave it at the day the last of them is from
    writer.write(&answer.lines);
    let known: HashSet<&str> = answer.lines.iter().map(|line| line.id.as_str()).collect();

    let json = ask.common.json;
    let as_json = |lines: &[LogLine]| lines.iter().map(line_of_json).collect::<String>();
    let mut text = match json {
        true => {
            if let Some(reason) = &answer.stopped {
                log::warn!("older lines may be missing: {reason}");
            }
            as_json(&answer.lines)
        }
        false => plain(&super::Answer::text(&answer, zone)),
    };
    let mut over = std::pin::pin!(async {
        match ask.length {
            Some(Length(length)) => tokio::time::sleep(Duration::from_millis(length as u64)).await,
            None => std::future::pending().await,
        }
    });
    let mut interrupted = std::pin::pin!(tokio::signal::ctrl_c());
    while out(&text)?.is_continue() {
        let mut lines = tokio::select! {
            () = &mut over => break,
            _ = &mut interrupted => break,
            event = tail.next() => match event {
                Some(LogEvent::Lines { lines }) => lines,
                Some(LogEvent::Expired) | None => {
                    return Err(Refusal::Unavailable("the lines stopped arriving".into()));
                }
            },
        };
        lines.retain(|line| !known.contains(line.id.as_str()));
        text = match json {
            true => as_json(&lines),
            false => plain(&writer.write(&lines)),
        };
    }
    drop(tail);
    tokio::time::sleep(GOODBYE).await;
    Ok(())
}
