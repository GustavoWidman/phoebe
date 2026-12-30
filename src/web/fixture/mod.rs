//! fixture mode: the site over a simulated fleet whose clock can be moved
//! to any moment, so the web app can be built and tested with no fleet at
//! all. every answer is a function of the moment alone ([story]), so a
//! moment looks the same however the clock got there.

mod fleet;
mod logs;
mod signal;
mod story;
mod world;

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::post,
};
use eyre::Result;
use futures_util::Stream;
use serde::Deserialize;
use tokio::{sync::watch, time::Instant};

#[cfg(test)]
pub use self::story::SETTLED;
pub use self::story::START;
use self::{
    logs::Filter,
    story::{DAY, HISTORY, HOUR, STEP},
};
use super::{
    feed::Feed,
    live::registry::Registry,
    push::{Push, endpoint_hash},
    query::{
        LatencyQuery, LineId, LogAroundQuery, LogPageQuery, LogQuery, LogTailQuery, LogVolumeQuery,
        Order, Pick, Refusal, Window,
    },
    session::{Key, Sessions},
    signin::Signin,
    site::{self, Access, Settings},
    source::{Found, Source},
    whois::{CAPABILITY, Peer, Whois},
    wire::{
        Alert, AlertDetail, AlertId, FixtureClock, Latency, LogContext, LogEvent, LogLine, LogPage,
        LogSource, LogVolume, Ms, PushView, Snapshot, Trends,
    },
};

/// the key the simulated fleet's devices subscribe with
pub const PUSH_KEY: &str =
    "BBgqG0VbQAPnBlmSzWD_uRkfTJJ7rNkfZc3HbxlUfhd8DBhqYt_DqIxDFK71gxU01Umj-1CqpRCOP0NQP_4183g";
/// the one subscription in the simulated fleet's list
pub const PUSH_SUBSCRIBED: &str = "https://web.push.apple.com/QGxfixture-iphone";

pub struct Fixture {
    clock: Mutex<Clock>,
    feed: Arc<Feed>,
    /// tails look again after every move
    moved: watch::Sender<()>,
}

struct Clock {
    /// where the timeline was at `set`, in milliseconds after [START]
    at: f64,
    set: Instant,
    /// timeline milliseconds per real millisecond; 0 holds the clock
    speed: f64,
}

impl Clock {
    /// where the timeline is, in milliseconds after [START]
    fn at(&self) -> f64 {
        self.at + self.speed * self.set.elapsed().as_secs_f64() * 1_000.0
    }
}

const TAIL_BATCH: usize = 1_000;
/// a line's id counts nanoseconds
const NS: i64 = 1_000_000;

impl Fixture {
    /// the fleet at the start of its timeline, its clock running at `speed`
    pub fn new(speed: f64) -> Arc<Self> {
        Arc::new(Self {
            clock: Mutex::new(Clock {
                at: 0.0,
                set: Instant::now(),
                speed: speed.max(0.0),
            }),
            feed: Feed::new(world::snapshot(START, DAY)),
            moved: watch::Sender::new(()),
        })
    }

    /// what `/api/push` answers for the simulated fleet
    pub fn push() -> PushView {
        PushView {
            key: PUSH_KEY.into(),
            subscribed: vec![endpoint_hash(PUSH_SUBSCRIBED)],
            edit: Some("agenix -e secrets/phoebe-push-subscriptions.age".into()),
        }
    }

    /// the registry the simulated fleet's machines are written
    pub fn registry() -> &'static Registry {
        static REGISTRY: LazyLock<Registry> = LazyLock::new(fleet::registry);
        &REGISTRY
    }

    /// who signs in to the simulated fleet
    pub fn peer() -> Peer {
        Peer {
            login: "gustavo@github".into(),
            device: "iphone".into(),
            capabilities: BTreeSet::from([CAPABILITY.to_owned()]),
        }
    }

    /// the whole simulated site, served at `origin`: the fleet, its clock,
    /// and, with `signin`, signing in on the same address anyone who asks
    /// as [Fixture::peer], under a session key made up for this run
    pub fn site(
        self: &Arc<Self>,
        web_dir: Option<PathBuf>,
        origin: &str,
        signin: bool,
    ) -> Result<Router> {
        let sessions = Arc::new(Sessions::new(vec![Key::generate()])?);
        let access = match signin {
            true => Access::Sessions {
                sessions: sessions.clone(),
                signin: vec![origin.to_owned()],
            },
            false => Access::Open,
        };
        let router = site::router(
            Source::Fixture(self.clone()),
            Settings {
                web_dir,
                access,
                push: Some(Push::Fixed(Self::push())),
            },
        )
        .merge(self.routes());
        if !signin {
            return Ok(router);
        }
        let signin = Signin {
            sessions,
            whois: Whois::Fixed(Self::peer()),
            capability: CAPABILITY.into(),
            origin: origin.to_owned(),
        };
        Ok(router.merge(signin.router()?))
    }

    /// publishes a snapshot at every scrape the running clock reaches
    pub fn run(self: &Arc<Self>) {
        let fixture = self.clone();
        let mut moved = self.moved.subscribe();
        tokio::spawn(async move {
            loop {
                let wait = fixture
                    .until_next_step()
                    .unwrap_or(Duration::from_secs(3_600));
                tokio::select! {
                    () = tokio::time::sleep(wait) => fixture.publish(),
                    // the seek published the moment it moved to
                    changed = moved.changed() => if changed.is_err() {
                        return;
                    },
                }
            }
        });
    }

    /// the moment it is in the simulated fleet, to the millisecond
    pub fn now(&self) -> i64 {
        START + self.clock.lock().unwrap().at() as i64
    }

    /// the last scrape: the moment the fleet, its series and alerts show
    fn moment(&self) -> i64 {
        self.now().div_euclid(STEP) * STEP
    }

    /// how long until the running clock reaches the next scrape
    fn until_next_step(&self) -> Option<Duration> {
        let clock = self.clock.lock().unwrap();
        if clock.speed == 0.0 {
            return None;
        }
        let at = clock.at();
        let next = ((at / STEP as f64).floor() + 1.0) * STEP as f64;
        Some(
            Duration::from_secs_f64((next - at) / clock.speed / 1_000.0) + Duration::from_millis(1),
        )
    }

    fn publish(&self) {
        self.feed.publish(world::snapshot(self.moment(), DAY));
    }

    pub fn feed(&self) -> &Arc<Feed> {
        &self.feed
    }

    /// moves the timeline to `t` seconds, or keeps it where it is, and runs
    /// it at `speed` from there, answering once the stream shows that moment
    pub fn seek(&self, t: Option<f64>, speed: f64) -> FixtureClock {
        let status = {
            let mut clock = self.clock.lock().unwrap();
            clock.at = t.map_or_else(|| clock.at(), |t| t.max(0.0) * 1_000.0);
            clock.set = Instant::now();
            clock.speed = speed.max(0.0);
            FixtureClock {
                t: clock.at / 1_000.0,
                speed: clock.speed,
                now: super::wire::Ms(START + clock.at as i64),
            }
        };
        self.publish();
        self.moved.send_replace(());
        status
    }

    /// `POST /fixture/seek?[t=<seconds>][&speed=<x>]`: moves the timeline,
    /// or keeps it where it is with no `t`, and holds it there, or runs it
    /// at `speed`
    pub fn routes(self: &Arc<Self>) -> Router {
        #[derive(Deserialize)]
        struct Seek {
            t: Option<f64>,
            #[serde(default)]
            speed: f64,
        }

        async fn seek(
            State(fixture): State<Arc<Fixture>>,
            Query(seek): Query<Seek>,
        ) -> Json<FixtureClock> {
            Json(fixture.seek(seek.t, seek.speed))
        }

        Router::new()
            .route("/fixture/seek", post(seek))
            .with_state(self.clone())
    }

    pub fn trends(&self, window: Window) -> Result<Trends, Refusal> {
        Ok(world::trends(&window.grid(self.moment())?))
    }

    pub fn latency(&self, query: &LatencyQuery) -> Result<Latency, Refusal> {
        world::latency(&query.service, &query.window.grid(self.moment())?)
    }

    pub fn look(&self, range: i64) -> Snapshot {
        world::snapshot(self.moment(), range)
    }

    pub fn alerts(&self, range: i64) -> Vec<Alert> {
        world::alerts(range, self.moment())
    }

    pub fn alert(&self, id: &AlertId) -> Result<AlertDetail, Refusal> {
        world::alert_detail(id, self.moment())
    }

    pub fn logs(&self, query: &LogPageQuery) -> Result<LogPage, Refusal> {
        let filter = filter(&query.lines)?;
        let limit = query.limit.clamp(1, LogPageQuery::MAX_LIMIT);
        let (floor, to, end) = self.reach(query.from, query.to);
        if query.order == Order::Oldest {
            let mut lines = newer(floor, to, limit + 1, &filter);
            let more = lines.len() > limit;
            lines.truncate(limit);
            let last = lines.last().filter(|_| more).map(|(id, _)| id.ns / NS);
            return Ok(LogPage {
                lines: lines.into_iter().rev().map(|(_, line)| line).collect(),
                before: None,
                searched_to: Ms(last.unwrap_or(end)),
            });
        }
        let mut upper = LineId {
            ns: (to + 1) * NS,
            hash: 0,
        };
        if let Some(before) = &query.before {
            let before = LineId::parse(before)
                .map_err(|_| Refusal::Invalid(format!("`before` is not a page's: {before}")))?;
            if key(before) < key(upper) {
                upper = before;
            }
        }
        let mut lines = older(upper, floor, limit + 1, &filter);
        let more = lines.len() > limit;
        lines.truncate(limit);
        let last = lines.last().filter(|_| more).map(|(id, _)| *id);
        Ok(LogPage {
            before: last.map(|id| id.to_string()),
            searched_to: Ms(last.map_or(floor, |id| id.ns / NS)),
            lines: lines.into_iter().map(|(_, line)| line).collect(),
        })
    }

    /// a time asked about: its first and last moments, and where a search ahead
    /// is through with it, a minute from now unless it ends before
    fn reach(&self, from: Option<Ms>, to: Option<Ms>) -> (i64, i64, i64) {
        let now = self.now();
        (
            from.map_or(0, |from| from.0).max(now - HISTORY),
            to.map_or(now, |to| (to.0 - 1).min(now)),
            to.map_or(now + 60_000, |to| to.0),
        )
    }

    pub fn find(
        &self,
        query: &LogQuery,
        (from, to): (Option<Ms>, Option<Ms>),
        order: Order,
        most: usize,
    ) -> Result<Found, Refusal> {
        let filter = filter(query)?;
        let (floor, to, end) = self.reach(from, to);
        let after = LineId {
            ns: (to + 1) * NS,
            hash: 0,
        };
        let (lines, reached) = match order {
            Order::Newest => (older(after, floor, most + 1, &filter), floor),
            Order::Oldest => (newer(floor, to, most + 1, &filter), end),
        };
        let found = Found {
            lines: lines.into_iter().map(|(_, line)| line).collect(),
            reached: Ms(reached),
            more: false,
            stopped: None,
        };
        Ok(found.cut_at(most))
    }

    pub fn logs_around(&self, query: &LogAroundQuery) -> Result<LogContext, Refusal> {
        let id = LineId::parse(&query.id)?;
        let n = query.n.clamp(1, LogAroundQuery::MAX_N);
        let filter = filter(&LogQuery {
            machine: Pick::one(&query.machine.0),
            unit: Pick::one(&query.unit),
            ..LogQuery::default()
        })?;
        let (at, now) = (id.ns / NS, self.now());
        let mut newer = Vec::new();
        let mut line = None;
        let mut from = at;
        while from <= now && newer.len() < n {
            let to = (from + HOUR - 1).min(now);
            for (other, found) in logs::between(from, to, &filter) {
                match key(other).cmp(&key(id)) {
                    std::cmp::Ordering::Less => {}
                    std::cmp::Ordering::Equal => line = Some(found),
                    std::cmp::Ordering::Greater => newer.push(found),
                }
            }
            if line.is_none() {
                break;
            }
            from = to + 1;
        }
        let line =
            line.ok_or_else(|| Refusal::Missing(format!("no line {id} of {}", query.unit)))?;
        newer.truncate(n);
        newer.reverse();
        let older = older(id, now - HISTORY, n, &filter);
        Ok(LogContext {
            newer,
            line,
            older: older.into_iter().map(|(_, line)| line).collect(),
        })
    }

    pub fn log_volume(&self, query: &LogVolumeQuery) -> Result<LogVolume, Refusal> {
        let filter = filter(&query.lines)?;
        Ok(logs::volume(
            &query.buckets(self.now())?,
            self.now(),
            &filter,
        ))
    }

    pub fn log_sources(&self) -> Vec<LogSource> {
        logs::sources(self.now())
    }

    /// the lines that arrive from now on, each time the clock moves past
    /// them, after those that arrived since `after`
    pub fn tail(
        self: &Arc<Self>,
        query: &LogTailQuery,
    ) -> Result<impl Stream<Item = LogEvent> + use<>, Refusal> {
        let filter = filter(&query.lines)?;
        let now = self.now();
        let after = query.after.as_deref().map(LineId::parse).transpose()?;
        let missed: Vec<LogLine> = after
            .map(|after| {
                let from = (after.ns / NS).max(now - HISTORY);
                let since = logs::between(from, now, &filter).into_iter();
                since
                    .filter(|(id, _)| key(*id) > key(after))
                    .map(|(_, line)| line)
                    .collect()
            })
            .unwrap_or_default();
        let state = (self.clone(), self.moved.subscribe(), now, filter, missed);
        Ok(futures_util::stream::unfold(
            state,
            |(fixture, mut moved, mut last, filter, mut lines)| async move {
                while lines.is_empty() {
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(1)) => {}
                        changed = moved.changed() => if changed.is_err() {
                            return None;
                        },
                    }
                    let now = fixture.now();
                    // moved back: the tail goes on from the new moment
                    if now > last {
                        let arrived = logs::between(last + 1, now, &filter);
                        lines = arrived.into_iter().map(|(_, line)| line).collect();
                    }
                    last = now;
                }
                let rest = lines.split_off(lines.len().min(TAIL_BATCH));
                Some((
                    LogEvent::Lines { lines },
                    (fixture, moved, last, filter, rest),
                ))
            },
        ))
    }
}

fn key(id: LineId) -> (i64, u64) {
    (id.ns, id.hash)
}

/// the newest lines before `upper`, `most` of them if there are as many from
/// `floor` on, newest first, looked for an hour at a time
fn older(upper: LineId, floor: i64, most: usize, filter: &Filter) -> Vec<(LineId, LogLine)> {
    let mut lines = Vec::new();
    let mut to = upper.ns / NS;
    while to >= floor && lines.len() < most {
        let from = (to - HOUR + 1).max(floor);
        let window = logs::between(from, to, filter);
        lines.extend(
            window
                .into_iter()
                .rev()
                .filter(|(id, _)| key(*id) < key(upper)),
        );
        to = from - 1;
    }
    lines.truncate(most);
    lines
}

/// the first lines of `[from, to]`, about `most` of them if there are as many,
/// oldest first, looked for an hour at a time
fn newer(mut from: i64, to: i64, most: usize, filter: &Filter) -> Vec<(LineId, LogLine)> {
    let mut lines = Vec::new();
    while from <= to && lines.len() < most {
        let upto = (from + HOUR - 1).min(to);
        lines.extend(logs::between(from, upto, filter));
        from = upto + 1;
    }
    lines
}

/// the lines a query wants, every name it gives checked against the fleet
fn filter(query: &LogQuery) -> Result<Filter, Refusal> {
    for name in query.machine.names() {
        if fleet::machine(name).is_none() {
            return Err(Refusal::Missing(format!("no machine {name}")));
        }
    }
    let mut filter = Filter {
        machine: query.machine.clone(),
        unit: query.unit.clone(),
        level: query.level,
        ..Filter::default()
    };
    filter.search(&query.q).map_err(Refusal::Invalid)?;
    Ok(filter)
}
