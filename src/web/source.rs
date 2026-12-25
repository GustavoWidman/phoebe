//! where the site's fleet comes from: every route asks the source, so the
//! real fleet and a simulated one answer through the same site

use std::sync::Arc;

use futures_util::{StreamExt, stream::BoxStream};

use super::{
    feed::Feed,
    fixture::Fixture,
    live::Live,
    query::{
        AlertsQuery, ChartsQuery, LogAroundQuery, LogPageQuery, LogTailQuery, LogVolumeQuery, Refusal,
    },
    wire::{
        Alert, AlertDetail, AlertId, Charts, LogContext, LogEvent, LogPage, LogSource, LogVolume,
        Trends,
    },
};

#[derive(Clone)]
pub enum Source {
    Fixture(Arc<Fixture>),
    Live(Arc<Live>),
}

impl Source {
    /// the fleet as every open stream shows it
    pub fn feed(&self) -> &Arc<Feed> {
        match self {
            Self::Fixture(fixture) => fixture.feed(),
            Self::Live(live) => live.feed(),
        }
    }

    pub async fn trends(&self) -> Result<Arc<Trends>, Refusal> {
        match self {
            Self::Fixture(fixture) => Ok(Arc::new(fixture.trends())),
            Self::Live(live) => live.trends().await,
        }
    }

    pub async fn charts(&self, query: &ChartsQuery) -> Result<Arc<Charts>, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.charts(query).map(Arc::new),
            Self::Live(live) => live.charts(query).await,
        }
    }

    pub async fn logs(&self, query: &LogPageQuery) -> Result<LogPage, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.logs(query),
            Self::Live(live) => live.logs(query).await,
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

    pub async fn alerts(&self, query: AlertsQuery) -> Result<Vec<Alert>, Refusal> {
        match self {
            Self::Fixture(fixture) => Ok(fixture.alerts(query.range.ms())),
            Self::Live(live) => live.alerts(query.range.ms()).await,
        }
    }

    pub async fn alert(&self, id: &AlertId) -> Result<AlertDetail, Refusal> {
        match self {
            Self::Fixture(fixture) => fixture.alert(id),
            Self::Live(live) => live.alert(id).await,
        }
    }
}
