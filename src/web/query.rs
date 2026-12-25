//! what a browser asks for, parsed from its query string at the edge, and
//! why an answer can be refused

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Deserializer, de::Error};

use super::{
    grid::Grid,
    wire::{Hostname, Ms, ServiceId, Subject},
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

/// which lines `GET /api/logs` and `GET /api/logs/tail` answer with; every
/// one given narrows them
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LogQuery {
    pub machine: Option<Hostname>,
    /// lines its unit wrote, or that name it
    pub unit: Option<String>,
    /// `<machine>/<name>`: lines its unit wrote on its machine; for a
    /// service with no unit, lines that name one of its probes' hosts
    #[serde(default, deserialize_with = "service")]
    pub service: Option<ServiceId>,
    /// found in a line's text or unit, ignoring case
    pub q: Option<String>,
}

/// `GET /api/logs`: a page of lines, older than `before` if given
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LogPageQuery {
    #[serde(flatten)]
    pub lines: LogQuery,
    /// the `before` of the previous page
    pub before: Option<String>,
    /// a query flattened into another arrives as text, numbers included
    #[serde(default = "LogPageQuery::default_limit", deserialize_with = "number")]
    pub limit: usize,
}

fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.parse()
        .map_err(|_| D::Error::custom(format!("`limit` is a number, not {text}")))
}

impl LogPageQuery {
    pub const MAX_LIMIT: usize = 1_000;

    fn default_limit() -> usize {
        100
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
