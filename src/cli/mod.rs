//! `phoebe status`, `alerts`, `logs`, `digest` and `units`: the fleet read
//! from a terminal, on any machine of it. coding agents are the main readers,
//! so an answer is plain text in few and short lines, says what it cuts and
//! how far it looked, and `--json` prints all of it.
//!
//! each command asks a [Source] and has an [Answer], which is either printed
//! as JSON or written out as text. the text says nothing the JSON does not.

mod alerts;
mod digest;
mod lines;
mod logs;
mod node;
mod status;
mod suggest;
mod template;
mod units;
mod verdict;
mod what;
mod when;

#[cfg(test)]
mod test;

use std::{
    io::{self, Write},
    ops::ControlFlow,
    path::PathBuf,
    process::ExitCode,
};

use clap::{Args, Subcommand};
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::web::{
    live::{Live, registry::Registry},
    query::Refusal,
    ready::Store,
    source::Source,
};

const FLEET: &str = "/etc/phoebe/fleet.json";

/// what `phoebe --help` ends with
pub const EXAMPLES: &str = "\
Examples:
  phoebe status                            what is wrong now, and how the fleet does
  phoebe status oracle-1/lavalink          one service, or a machine
  phoebe digest lab --since 6h -l warn     what a machine complained of, by pattern
  phoebe logs lab/sshd -n 50               the newest lines of a unit
  phoebe logs oracle-1 --around 14:57      what was written on both sides of a moment
  phoebe logs -g '\"timed out\" -probe' -f   the lines that arrive with a phrase in them
  phoebe alerts --since 3d                 what fires, and what resolved
  phoebe units lab                         which units write, and how many errors
";

#[derive(Subcommand, Clone, Debug)]
pub enum Command {
    /// Tell what is wrong now, and how the machines and services are doing
    Status(status::Ask),

    /// List the alerts that fire and those that resolved of late, or tell how
    /// one of them went
    Alerts(alerts::Ask),

    /// Print what was written: the newest lines unless told otherwise, the
    /// oldest first
    Logs(logs::Ask),

    /// Sum up what a stretch of log says: how often each pattern of line was
    /// written, the most severe and the new ones first
    Digest(digest::Ask),

    /// List the units that wrote in the last 24 hours, with how many lines
    /// and errors each wrote, the most errors first
    Units(units::Ask),
}

/// what every command takes
#[derive(Args, Clone, Debug)]
pub struct Common {
    /// Print the whole answer as JSON, its moments in epoch milliseconds
    #[arg(long)]
    json: bool,

    /// The node to read the fleet from; unless given, this machine if it is
    /// a node, or else the first node that answers
    #[arg(long, value_name = "NAME")]
    node: Option<String>,

    /// The fleet's registry, as every machine writes it
    #[arg(long, value_name = "FILE", default_value = FLEET)]
    fleet: PathBuf,
}

pub trait Answer: Serialize {
    /// what a reader is shown, the times as they are in `zone`
    fn text(&self, zone: &TimeZone) -> String;
}

impl Command {
    fn common(&self) -> &Common {
        match self {
            Self::Status(ask) => &ask.common,
            Self::Alerts(ask) => &ask.common,
            Self::Logs(ask) => &ask.common,
            Self::Digest(ask) => &ask.common,
            Self::Units(ask) => &ask.common,
        }
    }

    /// the stores its answer comes from
    fn stores(&self) -> &'static [Store] {
        match self {
            Self::Status(_) | Self::Alerts(_) => &[Store::Prometheus, Store::Alertmanager],
            Self::Logs(_) | Self::Digest(_) | Self::Units(_) => &[Store::Loki],
        }
    }
}

/// answers `command` on stdout, or says on stderr why it cannot
pub async fn run(command: &Command) -> ExitCode {
    match answer(command).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(refusal) => {
            eprintln!("phoebe: {}", plain(&refusal.to_string()));
            ExitCode::FAILURE
        }
    }
}

async fn answer(command: &Command) -> Result<(), Refusal> {
    let common = command.common();
    let registry = Registry::load(&common.fleet)
        .map_err(|error| Refusal::Unavailable(format!("{error:#}")))?;
    let node = node::choose(&registry, common.node.as_deref(), command.stores()).await?;
    let source = Source::Live(Live::new(registry, node));
    let zone = TimeZone::system();
    if let Command::Logs(ask) = command
        && ask.follow
    {
        return logs::follow(&source, ask, &zone, write).await;
    }
    write(&reply(command, &source, &zone).await?).map(drop)
}

/// what `command` prints of the fleet in `source`
async fn reply(command: &Command, source: &Source, zone: &TimeZone) -> Result<String, Refusal> {
    let json = command.common().json;
    Ok(match command {
        Command::Status(ask) => shown(&status::ask(source, ask).await?, json, zone),
        Command::Alerts(ask) => shown(&alerts::ask(source, ask, zone).await?, json, zone),
        Command::Logs(ask) => shown(&logs::ask(source, ask, zone).await?, json, zone),
        Command::Digest(ask) => shown(&digest::ask(source, ask, zone).await?, json, zone),
        Command::Units(ask) => shown(&units::ask(source, ask).await?, json, zone),
    })
}

fn shown(answer: &impl Answer, json: bool, zone: &TimeZone) -> String {
    match json {
        true => line_of_json(answer),
        false => plain(&answer.text(zone)),
    }
}

/// writes to stdout, and says whether its reader wants more: one that has seen
/// enough, as `head` has, is no error
fn write(text: &str) -> Result<ControlFlow<()>, Refusal> {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => Ok(ControlFlow::Continue(())),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(ControlFlow::Break(())),
        Err(error) => Err(Refusal::Unavailable(format!(
            "the answer could not be written: {error}"
        ))),
    }
}

/// `text` without the control characters that a line of some log could work
/// the terminal with
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\t' | '\n'))
        .collect()
}

/// one line of JSON, whose control characters are all escaped: JSON itself
/// lets those past ASCII's through
fn line_of_json(answer: &impl Serialize) -> String {
    let json = serde_json::to_string(answer).expect("an answer always serializes");
    let mut line = String::with_capacity(json.len() + 1);
    for c in json.chars() {
        match c.is_control() {
            true => line.push_str(&format!("\\u{:04x}", u32::from(c))),
            false => line.push(c),
        }
    }
    line + "\n"
}

/// `rows` in columns two blanks apart, the columns in `right` aligned to the
/// right
fn table(rows: &[Vec<String>], right: &[usize]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns)
        .map(|column| {
            let cells = rows.iter().filter_map(|row| row.get(column));
            cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
        })
        .collect();
    let mut table = String::new();
    for row in rows {
        let mut line = String::new();
        for (column, (cell, width)) in row.iter().zip(&widths).enumerate() {
            let cell = match right.contains(&column) {
                true => format!("{cell:>width$}"),
                false => format!("{cell:<width$}"),
            };
            line.push_str(&cell);
            line.push_str("  ");
        }
        table.push_str(line.trim_end());
        table.push('\n');
    }
    table
}

/// `text`, or as much of it as `most` characters are and how many are left out
fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}… +{}", &text[..end], text[end..].chars().count()),
        None => text.to_owned(),
    }
}

/// the word JSON has for a value that is one
fn word(value: impl Serialize) -> String {
    let word = serde_json::to_value(value).ok();
    word.as_ref()
        .and_then(|word| word.as_str())
        .unwrap_or_default()
        .to_owned()
}

/// `name=value`, the value in quotes where blanks would hide its end
fn pair(name: &str, value: &str) -> String {
    match value.is_empty() || value.contains(char::is_whitespace) {
        true => format!("{name}={value:?}"),
        false => format!("{name}={value}"),
    }
}

/// `no lines`, `1 line`, `2 lines`
fn count(n: usize, one: &str) -> String {
    match n {
        0 => format!("no {one}s"),
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    }
}
