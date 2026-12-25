//! what a browser asks for, parsed from its query string at the edge, and
//! why an answer can be refused

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Deserializer, de::Error};

use super::{
    grid::Grid,
    wire::{Hostname, Level, Ms, ServiceId, Subject},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Range {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "6h")]
    SixHours,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

impl Range {
    pub fn ms(self) -> i64 {
        const HOUR: i64 = 3_600_000;
        match self {
            Self::Hour => HOUR,
            Self::SixHours => 6 * HOUR,
            Self::Day => 24 * HOUR,
            Self::Week => 7 * 24 * HOUR,
            Self::Month => 30 * 24 * HOUR,
        }
    }
}

/// `GET /api/charts?of=fleet|machine:<name>|service:<machine>/<name>` with
/// `&range=`, or `&from=&to=` in epoch milliseconds
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "ChartsParams")]
pub struct ChartsQuery {
    pub of: Subject,
    pub window: Window,
}

/// the stretch of time a chart covers
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// the last this long
    Last(Range),
    Between(Ms, Ms),
}

#[derive(Deserialize)]
struct ChartsParams {
    #[serde(deserialize_with = "subject")]
    of: Subject,
    range: Option<Range>,
    from: Option<Ms>,
    to: Option<Ms>,
}

impl TryFrom<ChartsParams> for ChartsQuery {
    type Error = &'static str;

    fn try_from(params: ChartsParams) -> Result<Self, Self::Error> {
        let window = match (params.range, params.from, params.to) {
            (Some(range), None, None) => Window::Last(range),
            (None, Some(from), Some(to)) => Window::Between(from, to),
            _ => return Err("give either `range`, or both `from` and `to`"),
        };
        Ok(Self {
            of: params.of,
            window,
        })
    }
}

impl Window {
    const SHORTEST: i64 = 5 * 60_000;
    const LONGEST: i64 = 90 * 24 * 3_600_000;
    /// how far ahead of the server a browser's clock may run
    const AHEAD: i64 = 60_000;

    /// the points it holds when `now` is the last moment measured
    pub fn grid(self, now: i64) -> Result<Grid, Refusal> {
        let (from, to) = match self {
            Self::Last(range) => return Ok(Grid::last(range.ms(), now)),
            Self::Between(Ms(from), Ms(to)) => (from, to),
        };
        let invalid = |reason: &str| Err(Refusal::Invalid(reason.into()));
        // the edges are the browser's to choose, so their difference may not fit
        match to.checked_sub(from) {
            _ if to > now.saturating_add(Self::AHEAD) => invalid("`to` is in the future"),
            Some(span) if span < Self::SHORTEST => {
                invalid("`from` is at least 5 minutes before `to`")
            }
            Some(span) if span <= Self::LONGEST => Ok(Grid::between(from, to.min(now))),
            _ => invalid("`from` is at most 90 days before `to`"),
        }
    }
}

fn subject<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Subject, D::Error> {
    let of = String::deserialize(deserializer)?;
    match of.split_once(':') {
        None if of == "fleet" => Ok(Subject::Fleet),
        Some(("machine", name)) => Ok(Subject::Machine(Hostname::from(name))),
        Some(("service", path)) => ServiceId::parse(path).map(Subject::Service).ok_or_else(|| {
            D::Error::custom(format!(
                "`of` names a service as service:<machine>/<name>, not {of}"
            ))
        }),
        _ => Err(D::Error::custom(format!(
            "`of` is fleet, machine:<name> or service:<machine>/<name>, not {of}"
        ))),
    }
}

fn service<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<ServiceId>, D::Error> {
    let Some(path) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };
    ServiceId::parse(&path)
        .map(Some)
        .ok_or_else(|| D::Error::custom(format!("`service` is <machine>/<name>, not {path}")))
}

/// names to pick lines by, as a comma-separated list: any of `only`, or any
/// at all where there is none, but none of `not`, which a leading `!` marks
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    pub only: Vec<String>,
    pub not: Vec<String>,
}

impl Pick {
    pub fn parse(list: &str) -> Self {
        let (not, only): (Vec<&str>, Vec<&str>) = list
            .split(',')
            .map(str::trim)
            .filter(|item| !item.trim_start_matches('!').is_empty())
            .partition(|item| item.starts_with('!'));
        Self {
            only: only.into_iter().map(str::to_owned).collect(),
            not: not.into_iter().map(|item| item[1..].to_owned()).collect(),
        }
    }

    /// this one name
    pub fn one(name: &str) -> Self {
        Self {
            only: vec![name.to_owned()],
            not: Vec::new(),
        }
    }

    pub fn admits(&self, name: &str) -> bool {
        (self.only.is_empty() || self.only.iter().any(|only| only == name))
            && !self.not.iter().any(|not| not == name)
    }

    /// every name it gives, wanted or not
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.only.iter().chain(&self.not)
    }
}

impl<'de> Deserialize<'de> for Pick {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::parse(&String::deserialize(deserializer)?))
    }
}

/// what a line has to hold, or must not. case is ignored
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub wanted: bool,
    pub pattern: Pattern,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// a word or a phrase, as it stands
    Text(String),
    /// an RE2 regular expression
    Regex(String),
}

/// a search: `words all "a phrase" -not -"a phrase" /reg(ular|ex)/`, every
/// term of which has to hold for a line
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search(pub Vec<Term>);

impl Search {
    /// the search, or in plain words why it cannot be read
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut terms = Vec::new();
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let bare = rest
                .strip_prefix('-')
                .filter(|after| !after.is_empty() && !after.starts_with(char::is_whitespace));
            let wanted = bare.is_none();
            let (pattern, after) = term(bare.unwrap_or(rest))?;
            if let Some(pattern) = pattern {
                terms.push(Term { wanted, pattern });
            }
            rest = after.trim_start();
        }
        Ok(Self(terms))
    }
}

impl<'de> Deserialize<'de> for Search {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::parse(&String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// the term a search begins with, none where it is an empty phrase, and
/// what follows it
fn term(text: &str) -> Result<(Option<Pattern>, &str), String> {
    if let Some(inside) = text.strip_prefix('"') {
        let (phrase, after) = inside
            .split_once('"')
            .ok_or_else(|| format!("the quote before {inside:?} is never closed"))?;
        let pattern = (!phrase.is_empty()).then(|| Pattern::Text(phrase.to_owned()));
        return Ok((pattern, after));
    }
    let word = &text[..text.find(char::is_whitespace).unwrap_or(text.len())];
    if let Some((pattern, after)) = slashed(text, word) {
        regex::Regex::new(&pattern).map_err(|error| {
            // the last line says what is wrong, those above it draw where
            let error = error.to_string();
            let reason = error.lines().last().unwrap_or_default();
            format!(
                "/{pattern}/ is not a regular expression: {}",
                reason.trim_start_matches("error: ")
            )
        })?;
        return Ok((Some(Pattern::Regex(pattern)), after));
    }
    Ok((Some(Pattern::Text(word.to_owned())), &text[word.len()..]))
}

/// the expression between slashes a text begins with, and what follows it. a
/// path such as `/var/log/x` is a word
fn slashed<'a>(text: &'a str, word: &str) -> Option<(String, &'a str)> {
    let inside = text.strip_prefix('/')?;
    // a word with a slash of its own can only be closed by its last one
    let path = word[1..].contains('/');
    let end = inside
        .match_indices('/')
        .map(|(at, _)| at)
        .filter(|at| !inside[..*at].ends_with('\\'))
        .find(|at| {
            let after = &inside[at + 1..];
            after.is_empty() || after.starts_with(char::is_whitespace)
        })
        .filter(|at| *at > 0 && (!path || at + 2 <= word.len()))?;
    Some((inside[..end].replace("\\/", "/"), &inside[end + 1..]))
}

/// which lines the routes under `GET /api/logs` answer with; every one
/// given narrows them
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct LogQuery {
    pub machine: Pick,
    /// units as lines name them. a launchd label stands for the log file
    /// named after it
    pub unit: Pick,
    /// `<machine>/<name>`: lines its unit wrote on its machine; for a
    /// service with no unit, lines that name one of its probes' hosts
    #[serde(deserialize_with = "service")]
    pub service: Option<ServiceId>,
    /// the least severe level wanted
    pub level: Option<Level>,
    /// found in a line as it was written
    pub q: Search,
    /// `raw=1`: each line's text as it was written, but for terminal codes
    #[serde(deserialize_with = "flag")]
    pub raw: bool,
}

/// `GET /api/logs`: a page of lines, the newest first
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LogPageQuery {
    #[serde(flatten)]
    pub lines: LogQuery,
    /// the moments the lines are from, `to` left out
    #[serde(default, deserialize_with = "moment")]
    pub from: Option<Ms>,
    #[serde(default, deserialize_with = "moment")]
    pub to: Option<Ms>,
    /// the `before` of the previous page
    pub before: Option<String>,
    #[serde(default = "LogPageQuery::default_limit", deserialize_with = "number")]
    pub limit: usize,
}

/// a query flattened into another arrives as text, numbers included
fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.parse()
        .map_err(|_| D::Error::custom(format!("a number is wanted, not {text}")))
}

fn moment<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Ms>, D::Error> {
    let text = String::deserialize(deserializer)?;
    // a moment in nanoseconds has to fit
    text.parse()
        .ok()
        .filter(|ms| (0..i64::MAX / 1_000_000).contains(ms))
        .map(|ms| Some(Ms(ms)))
        .ok_or_else(|| D::Error::custom(format!("a moment is milliseconds since 1970, not {text}")))
}

fn flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    match String::deserialize(deserializer)?.as_str() {
        "1" | "true" => Ok(true),
        "" | "0" | "false" => Ok(false),
        other => Err(D::Error::custom(format!("`raw` is 1 or 0, not {other}"))),
    }
}

impl LogPageQuery {
    pub const MAX_LIMIT: usize = 1_000;

    fn default_limit() -> usize {
        200
    }
}

/// `GET /api/logs/tail`: the lines that arrive from here on
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LogTailQuery {
    #[serde(flatten)]
    pub lines: LogQuery,
    /// the id of the newest line the browser has: the tail starts with what
    /// arrived since
    pub after: Option<String>,
}

/// `GET /api/logs/around`: what one unit wrote around a line
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LogAroundQuery {
    pub id: String,
    pub machine: Hostname,
    pub unit: String,
    /// how many lines each way
    #[serde(default = "LogAroundQuery::default_n")]
    pub n: usize,
    #[serde(default, deserialize_with = "flag")]
    pub raw: bool,
}

impl LogAroundQuery {
    pub const MAX_N: usize = 200;

    fn default_n() -> usize {
        40
    }
}

/// `GET /api/logs/volume`: how many lines there are over time
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LogVolumeQuery {
    #[serde(flatten)]
    pub lines: LogQuery,
    #[serde(deserialize_with = "moment")]
    pub from: Option<Ms>,
    #[serde(deserialize_with = "moment")]
    pub to: Option<Ms>,
}

impl LogVolumeQuery {
    /// the longest time it counts over: what the log store keeps
    const LONGEST: i64 = 30 * 24 * 3_600_000;

    /// the first bucket's start, the length of each, and how many there are:
    /// 120 at most, on round times
    pub fn buckets(&self) -> Result<(i64, i64, usize), Refusal> {
        const STEPS: [i64; 18] = [
            1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1_800, 3_600, 7_200, 10_800, 21_600,
            43_200, 86_400,
        ];
        let (Some(from), Some(to)) = (self.from, self.to) else {
            return Err(Refusal::Invalid("`from` and `to` are both needed".into()));
        };
        let span = to.0 - from.0;
        if span <= 0 {
            return Err(Refusal::Invalid("`from` has to come before `to`".into()));
        }
        if span > Self::LONGEST {
            return Err(Refusal::Invalid("logs are kept for 30 days".into()));
        }
        let step = STEPS
            .into_iter()
            .map(|step| step * 1_000)
            .find(|step| span <= step * 119)
            .unwrap_or(86_400_000);
        let start = from.0.div_euclid(step) * step;
        Ok((start, step, ((to.0 - start + step - 1) / step) as usize))
    }
}

/// a line's id: when it was written, in nanoseconds, and a hash of the
/// stream it is in and its text
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LineId {
    pub ns: i64,
    pub hash: u64,
}

impl LineId {
    pub fn parse(id: &str) -> Result<Self, Refusal> {
        let parsed = id.split_once('-').and_then(|(ns, hash)| {
            Some(Self {
                ns: ns
                    .parse()
                    .ok()
                    .filter(|ns| (0..i64::MAX / 2).contains(ns))?,
                hash: u64::from_str_radix(hash, 16).ok()?,
            })
        });
        parsed.ok_or_else(|| Refusal::Invalid(format!("not the id of a line: {id}")))
    }
}

impl std::fmt::Display for LineId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-{:016x}", self.ns, self.hash)
    }
}

/// `GET /api/alerts?range=`, 24 hours unless given
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct AlertsQuery {
    #[serde(default = "AlertsQuery::default_range")]
    pub range: Range,
}

impl AlertsQuery {
    fn default_range() -> Range {
        Range::Day
    }
}

/// why a request has no answer
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// it asks for something that cannot exist, such as a time to come
    Invalid(String),
    /// it names something the fleet does not have
    Missing(String),
    /// a store it needs did not answer
    Unavailable(String),
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Self::Invalid(reason) => (StatusCode::BAD_REQUEST, reason).into_response(),
            Self::Missing(reason) => (StatusCode::NOT_FOUND, reason).into_response(),
            Self::Unavailable(reason) => (StatusCode::SERVICE_UNAVAILABLE, reason).into_response(),
        }
    }
}
