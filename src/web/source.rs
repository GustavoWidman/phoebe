//! where the site's fleet comes from: every route asks the source, so the
//! real fleet and a simulated one answer through the same site

use std::{sync::Arc, time::Duration};

use futures_util::{StreamExt, stream::BoxStream};

use super::{
    feed::Feed,
    fixture::Fixture,
    live::{Live, registry::Registry},
    query::{
        AlertsQuery, LatencyQuery, LogAroundQuery, LogPageQuery, LogQuery, LogTailQuery,
        LogVolumeQuery, Order, Refusal, Window,
    },
    wire::{
        Alert, AlertDetail, AlertId, Hostname, Latency, LogContext, LogEvent, LogLine, LogPage,
        LogSource, LogVolume, Ms, Snapshot, Trends,
    },
};

/// the lines of some time that come first, looking from one of its ends
pub struct Found {
    /// in the order they were come by
    pub lines: Vec<LogLine>,
    /// no line is missing from where it began to here
    pub reached: Ms,
    /// whether there may be more past there
    pub more: bool,
    /// why it stopped there, when that was not for having found enough
    pub stopped: Option<String>,
}

impl Found {
    /// the first `most` of `lines`, and that there are more if any is left out
    pub(super) fn cut_at(mut self, most: usize) -> Self {
        if self.lines.len() > most {
            self.lines.truncate(most);
            self.reached = self.lines.last().map_or(self.reached, |line| line.at);
            self.more = true;
        }
        self
    }
}

#[derive(Clone)]
pub enum Source {
    Fixture(Arc<Fixture>),
    Live(Arc<Live>),
}

impl Source {
    /// the moment it is in the fleet
    pub fn now(&self) -> Ms {
        match self {
            Self::Fixture(fixture) => Ms(fixture.now()),
            Self::Live(_) => Ms::now(),
        }
    }

    pub fn registry(&self) -> &Registry {
        match self {
            Self::Fixture(_) => Fixture::registry(),
            Self::Live(live) => live.registry(),
        }
    }

    /// the node the fleet is seen from
    pub fn node(&self) -> &Hostname {
        match self {
            Self::Fixture(_) => &Fixture::registry().machine,
            Self::Live(live) => live.node(),
        }
    }

    /// the fleet as it is now, asked for once, with the alerts that resolved
    /// within `range` ms
    pub async fn look(&self, range: i64) -> Result<Snapshot, Refusal> {
        match self {
            Self::Fixture(fixture) => Ok(fixture.look(range)),
            Self::Live(live) => live.look(range).await,
        }
    }

    pub fn feed(&self) -> &Arc<Feed> {
        match self {
            Self::Fixture(fixture) => fixture.feed(),
            Self::Live(live) => live.feed(),
        }
    }

    pub async fn trends(&self, window: Window) -> Result<Trends, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.trends(window),
            Self::Live(live) => live.trends(window).await,
        }
    }

    pub async fn latency(&self, query: &LatencyQuery) -> Result<Latency, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.latency(query),
            Self::Live(live) => live.latency(query).await,
        }
    }

    pub async fn logs(&self, query: &LogPageQuery) -> Result<LogPage, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.logs(query),
            Self::Live(live) => live.logs(query).await,
        }
    }

    /// the first `most` lines `query` wants in `[from, to)`, from the end
    /// `order` says, as far as `patience` allows. unlike a page it can hold a
    /// whole day
    pub async fn find(
        &self,
        query: &LogQuery,
        (from, to): (Option<Ms>, Option<Ms>),
        order: Order,
        most: usize,
        patience: Duration,
    ) -> Result<Found, Refusal> {
        if most == 0 {
            return Ok(Found {
                lines: Vec::new(),
                reached: match order {
                    Order::Newest => to.unwrap_or_else(|| self.now()),
                    Order::Oldest => from.unwrap_or(Ms(0)),
                },
                more: true,
                stopped: None,
            });
        }
        match self {
            Self::Fixture(fixture) => fixture.find(query, (from, to), order, most),
            Self::Live(live) => live.find(query, (from, to), order, most, patience).await,
        }
    }

    pub async fn tail(
        &self,
        query: &LogTailQuery,
    ) -> Result<BoxStream<'static, LogEvent>, Refusal> {
        match self {
            Self::Fixture(fixture) => Ok(fixture.tail(query)?.boxed()),
            Self::Live(live) => Ok(live.tail(query).await?.boxed()),
        }
    }

    pub async fn logs_around(&self, query: &LogAroundQuery) -> Result<LogContext, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.logs_around(query),
            Self::Live(live) => live.logs_around(query).await,
        }
    }

    pub async fn log_volume(&self, query: &LogVolumeQuery) -> Result<LogVolume, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.log_volume(query),
            Self::Live(live) => live.log_volume(query).await,
        }
    }

    pub async fn log_sources(&self) -> Result<Arc<Vec<LogSource>>, Refusal> {
        match self {
            Self::Fixture(fixture) => Ok(Arc::new(fixture.log_sources())),
            Self::Live(live) => live.log_sources().await,
        }
    }

    pub fn alerts(&self, query: AlertsQuery) -> Vec<Alert> {
        match self {
            Self::Fixture(fixture) => fixture.alerts(query.range.ms()),
            Self::Live(live) => live.alerts(query.range.ms()),
        }
    }

    pub async fn alert(&self, id: &AlertId) -> Result<AlertDetail, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.alert(id),
            Self::Live(live) => live.alert(id).await,
        }
    }
}
