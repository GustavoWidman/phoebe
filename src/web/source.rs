//! where the site's fleet comes from: every route asks the source, so the
//! real fleet and a simulated one answer through the same site

use std::sync::Arc;

use futures_util::{StreamExt, stream::BoxStream};

use super::{
    feed::Feed,
    fixture::Fixture,
    live::Live,
    query::{AlertsQuery, ChartsQuery, LogPageQuery, LogQuery, Refusal},
    wire::{Alert, AlertDetail, AlertId, Charts, LogEvent, LogPage, Trends},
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

    pub async fn tail(&self, query: &LogQuery) -> Result<BoxStream<'static, LogEvent>, Refusal> {
        match self {
            Self::Fixture(fixture) => Ok(fixture.tail(query)?.boxed()),
            Self::Live(live) => Ok(live.tail(query).await?.boxed()),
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
