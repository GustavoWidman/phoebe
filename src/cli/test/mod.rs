//! the commands over the simulated fleet, its clock held, as a reader three
//! hours behind UTC sees them

mod alerts;
mod digest;
mod logs;
mod node;
mod status;
mod suggest;
mod template;
mod units;
mod verdict;
mod when;

use clap::Parser;
use jiff::tz::{TimeZone, offset};
use serde_json::Value;

use super::{Command, reply};
use crate::{
    Cli,
    web::{fixture::Fixture, query::Refusal, source::Source},
};

/// the simulated fleet `t` seconds after its timeline starts
fn fleet(t: f64) -> Source {
    let fixture = Fixture::new(0.0);
    fixture.seek(Some(t), 0.0);
    Source::Fixture(fixture)
}

fn zone() -> TimeZone {
    TimeZone::fixed(offset(-3))
}

/// `phoebe <line>` as a shell reads it
fn command(line: &str) -> Command {
    let script = format!("phoebe() {{ printf '%s\\0' phoebe \"$@\"; }}; phoebe {line}");
    let words = std::process::Command::new("sh")
        .args(["-c", &script])
        .output()
        .unwrap();
    let words = String::from_utf8(words.stdout).unwrap();
    match Cli::try_parse_from(words.split_terminator('\0'))
        .unwrap_or_else(|error| panic!("{line}: {error}"))
        .command
    {
        crate::Command::Ask(command) => *command,
        crate::Command::Web(_) => panic!("{line} is no question"),
    }
}

/// what `phoebe <line>` prints at the start of the timeline
async fn says(line: &str) -> Result<String, Refusal> {
    reply(&command(line), &fleet(0.0), &zone()).await
}

async fn refuses(line: &str) -> String {
    says(line).await.unwrap_err().to_string()
}

async fn json(line: &str) -> Value {
    let line = match line.contains("--json") {
        true => line.to_owned(),
        false => format!("{line} --json"),
    };
    serde_json::from_str(&says(&line).await.unwrap()).unwrap()
}
