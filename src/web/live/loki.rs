//! the node's Loki, which holds every machine's logs: pages of lines over
//! its HTTP API, and the lines that arrive over its tail websocket

use std::{fmt, sync::Arc, time::Duration};

use eyre::{Result, WrapErr, bail, eyre};
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use tokio::sync::Semaphore;
use tokio_tungstenite::tungstenite::{
    Message, client::IntoClientRequest, http::HeaderValue, http::Request,
};

use super::{
    prometheus::Labels,
    read::{Written, plain, read},
};
use crate::web::{
    query::LineId,
    wire::{Hostname, Level, LogLine, Ms},
};

/// how many queries this phoebe asks Loki at once; the others wait
const AT_ONCE: usize = 8;
/// the most lines Loki answers a query with, its own default
pub const MOST: usize = 5_000;
/// asks for streams by their labels alone. without it Loki splits a stream
/// by the level it guesses for each line, and the lines' order with it
const BY_LABELS: (&str, &str) = ("X-Loki-Response-Encoding-Flags", "categorize-labels");

/// one line as Loki stores it, with the labels of its stream
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// epoch nanoseconds
    pub ns: i64,
    pub labels: Arc<Labels>,
    pub line: String,
}

impl Entry {
    fn label(&self, name: &str) -> Option<&str> {
        self.labels.get(name).map(String::as_str)
    }

    /// the same in every answer: Loki keeps no two lines of one stream, one
    /// moment and one text
    pub fn id(&self) -> LineId {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let stream = ["machine", "unit", "file", "level"].map(|name| self.label(name));
        for part in stream.into_iter().map(Option::unwrap_or_default) {
            for byte in part.bytes().chain([0]) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        for byte in self.line.bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        LineId { ns: self.ns, hash }
    }

    /// the line as the web app reads it, none for one that says nothing. the
    /// data plane labels a line from the journal with `machine`, `unit` and
    /// `level`, and one from a file on darwin with `machine` and `file`.
    /// `raw` keeps the text as it was written
    pub fn log_line(&self, raw: bool) -> Option<LogLine> {
        let at = Ms(self.ns.div_euclid(1_000_000));
        let machine = self.label("machine").unwrap_or("unknown");
        let filed = self.label("level").map(level);
        let reading = read(Written {
            line: &self.line,
            at,
            machine,
            filed,
        });
        let line = |level, text, fields, more| LogLine {
            id: self.id().to_string(),
            at,
            machine: Hostname::from(machine),
            unit: self
                .label("unit")
                .or_else(|| self.label("file"))
                .unwrap_or("unknown")
                .to_owned(),
            level,
            text,
            fields,
            more,
        };
        if raw {
            let text = plain(&self.line);
            let (level, more) = match reading {
                Some(reading) => (reading.level, reading.more),
                None => (filed.unwrap_or(Level::Info), false),
            };
            return (!text.is_empty()).then(|| line(level, text.into_owned(), Vec::new(), more));
        }
        reading.map(|reading| line(reading.level, reading.text, reading.fields, reading.more))
    }
}

/// a syslog level, or the names Loki guesses
pub fn level(name: &str) -> Level {
    match name {
        "emerg" | "alert" | "crit" | "critical" | "err" | "error" | "fatal" => Level::Error,
        "warning" | "warn" => Level::Warn,
        "debug" | "trace" => Level::Debug,
        _ => Level::Info,
    }
}

/// why Loki has no answer
#[derive(Debug)]
pub enum Failure {
    /// it cannot read the query, a regular expression most likely
    Refused(String),
    /// it did not finish in time, or gave up: a shorter time may do
    Slow(String),
    /// it is not there, or answered what is not lines
    Broken(eyre::Report),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(reason) => write!(f, "loki refused: {reason}"),
            Self::Slow(reason) => write!(f, "loki is slow: {reason}"),
            Self::Broken(error) => write!(f, "{error:#}"),
        }
    }
}

impl std::error::Error for Failure {}

/// what a tail sends
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tailed {
    /// oldest first
    Lines(Vec<Entry>),
    /// Loki left lines out, as the tail did not keep up
    Behind,
    /// nothing, but the tail is alive
    Alive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Backward,
    Forward,
}

#[derive(Clone)]
pub struct Loki {
    http: reqwest::Client,
    /// `host:port`
    authority: String,
    asking: Arc<Semaphore>,
}

impl Loki {
    pub fn new(authority: String, timeout: Duration) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(timeout)
                .build()
                .expect("a plain HTTP client always builds"),
            authority,
            asking: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    /// the body of a query's answer
    pub async fn get(&self, path: &str, params: &[(&str, String)]) -> Result<String, Failure> {
        let _turn = self.asking.acquire().await;
        let failed = |error: reqwest::Error| match error.is_timeout() {
            true => Failure::Slow(format!("{} did not answer in time", self.authority)),
            false => Failure::Broken(
                eyre::Report::new(error).wrap_err(format!("{} did not answer", self.authority)),
            ),
        };
        let response = self
            .http
            .get(format!("http://{}/loki/api/v1/{path}", self.authority))
            .header(BY_LABELS.0, BY_LABELS.1)
            .query(params)
            .send()
            .await
            .map_err(failed)?;
        let status = response.status();
        let body = response.text().await.map_err(failed)?;
        match status.as_u16() {
            200..300 => Ok(body),
            400 => Err(Failure::Refused(body.trim().to_owned())),
            // its own deadlines, and its queue being full
            429 | 500..600 => Err(Failure::Slow(format!("{status}: {}", body.trim()))),
            _ => Err(Failure::Broken(eyre!(
                "{} answered {status}: {}",
                self.authority,
                body.trim()
            ))),
        }
    }

    /// lines of `logql` from `start` up to, not including, `end`, epoch
    /// nanoseconds: the newest `limit` of them going backward, the oldest
    /// going forward
    pub async fn range_body(
        &self,
        logql: &str,
        start: i64,
        end: i64,
        limit: usize,
        direction: Direction,
    ) -> Result<String, Failure> {
        let direction = match direction {
            Direction::Backward => "backward",
            Direction::Forward => "forward",
        };
        self.get(
            "query_range",
            &[
                ("query", logql.to_owned()),
                ("start", start.to_string()),
                ("end", end.to_string()),
                ("limit", limit.to_string()),
                ("direction", direction.to_owned()),
            ],
        )
        .await
    }

    /// going backward, the lines of one stream and one moment come in the
    /// reverse of the order they were written in. going forward they come in
    /// no order to rely on
    pub async fn range(
        &self,
        logql: &str,
        start: i64,
        end: i64,
        limit: usize,
        direction: Direction,
    ) -> Result<Vec<Entry>, Failure> {
        let body = self.range_body(logql, start, end, limit, direction).await?;
        streams(&body)
            .wrap_err_with(|| format!("asking {logql}"))
            .map_err(Failure::Broken)
    }

    /// the lines of `logql` that arrive, and those since `start`, epoch
    /// nanoseconds, until Loki closes the tail
    pub async fn tail(
        &self,
        logql: &str,
        start: i64,
    ) -> Result<impl Stream<Item = Tailed> + Send + use<>> {
        let (socket, _) = tokio_tungstenite::connect_async(self.tail_request(logql, start)?)
            .await
            .wrap_err_with(|| format!("{} refused a tail", self.authority))?;
        // a stream that ends at the first error, as nothing follows one
        Ok(socket
            .take_while(|message| std::future::ready(message.is_ok()))
            .map(|message| match message {
                Ok(Message::Text(text)) => tailed(text.as_str()).unwrap_or_else(|error| {
                    log::warn!("a tail sent what is not a batch of lines: {error:#}");
                    Tailed::Behind
                }),
                _ => Tailed::Alive,
            }))
    }

    pub fn tail_request(&self, logql: &str, start: i64) -> Result<Request<()>> {
        let url = format!(
            "ws://{}/loki/api/v1/tail?query={}&start={start}&delay_for=0&limit={MOST}",
            self.authority,
            url_encode(logql)
        );
        let mut request = url.into_client_request()?;
        request
            .headers_mut()
            .insert(BY_LABELS.0, HeaderValue::from_static(BY_LABELS.1));
        Ok(request)
    }
}

/// percent-encodes everything but the unreserved characters
fn url_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[derive(Deserialize)]
struct RawStream {
    stream: Labels,
    values: Vec<RawLine>,
}

/// a line's time and text, and any metadata of its own beside them
#[derive(Deserialize)]
#[serde(untagged)]
enum RawLine {
    Bare(String, String),
    Described(String, String, serde::de::IgnoredAny),
}

fn entries(streams: Vec<RawStream>) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for stream in streams {
        let labels = Arc::new(stream.stream);
        for value in stream.values {
            let (RawLine::Bare(ns, line) | RawLine::Described(ns, line, _)) = value;
            entries.push(Entry {
                ns: ns
                    .parse()
                    .map_err(|_| eyre!("{ns} is not a time in nanoseconds"))?,
                labels: labels.clone(),
                line,
            });
        }
    }
    Ok(entries)
}

/// a `query_range` answer's lines, in no particular order
pub fn streams(body: &str) -> Result<Vec<Entry>> {
    #[derive(Deserialize)]
    struct Answer {
        status: String,
        data: Data,
    }
    #[derive(Deserialize)]
    struct Data {
        #[serde(rename = "resultType")]
        kind: String,
        result: serde_json::Value,
    }

    let answer: Answer = serde_json::from_str(body).wrap_err("not an answer of Loki's API")?;
    if answer.status != "success" {
        bail!("Loki refused: {}", answer.status);
    }
    if answer.data.kind != "streams" {
        bail!("expected streams of lines, not a {}", answer.data.kind);
    }
    entries(serde_json::from_value(answer.data.result).wrap_err("not streams of lines")?)
}

/// one message of a tail
pub fn tailed(message: &str) -> Result<Tailed> {
    #[derive(Deserialize)]
    struct Batch {
        streams: Option<Vec<RawStream>>,
        dropped_entries: Option<Vec<serde::de::IgnoredAny>>,
    }
    let batch: Batch = serde_json::from_str(message).wrap_err("not a message of Loki's tail")?;
    if batch
        .dropped_entries
        .is_some_and(|dropped| !dropped.is_empty())
    {
        return Ok(Tailed::Behind);
    }
    let mut entries = entries(batch.streams.unwrap_or_default())?;
    entries.sort_by_key(|entry| entry.ns);
    Ok(Tailed::Lines(entries))
}
