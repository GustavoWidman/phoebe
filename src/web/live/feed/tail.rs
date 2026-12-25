//! the lines that arrive, as they do. Loki ends a tail after an hour, when it
//! restarts, and leaves lines out of one that does not keep up; each time the
//! tail is opened again and the store is read from its newest line on, so a
//! browser sees every line written since, once. older lines that a machine
//! sends in one go after an outage, faster than Loki passes them on, are left
//! to the pages: they are no news, and there can be any number of them

use std::{
    collections::{HashSet, VecDeque},
    pin::pin,
    time::Duration,
};

use futures_util::{Stream, StreamExt};
use log::{debug, warn};
use tokio::{sync::mpsc, time::Instant};

use super::{HISTORY, MS, Walk};
use crate::web::{
    live::{
        LOCAL, Live,
        logs::{self, Plan},
        loki::{Direction, Entry, Failure, Loki, Tailed},
        now,
    },
    query::{LineId, LogTailQuery, Refusal},
    wire::LogEvent,
};

/// lines that arrive this close together are sent together
const GATHER: Duration = Duration::from_millis(250);
const BATCH: usize = 1_000;
/// a machine sends its lines a second or more after they were written, and
/// not in step with the others, so a line can arrive after a later one. this
/// much before the last line is read again
const OVERLAP: i64 = 5_000 * MS;
/// the ids kept to tell what was already sent: more than arrive in
/// [OVERLAP] but for the worst of bursts
const REMEMBERED: usize = 50_000;
/// a tail that says nothing for this long, not even a ping, is gone
const SILENCE: Duration = Duration::from_secs(60);
/// between attempts to open a tail again: the first, and the longest
const RETRY: (Duration, Duration) = (Duration::from_millis(250), Duration::from_secs(10));

#[derive(Default)]
struct Sent {
    ids: HashSet<LineId>,
    order: VecDeque<LineId>,
}

impl Sent {
    fn first(&mut self, id: LineId) -> bool {
        if !self.ids.insert(id) {
            return false;
        }
        self.order.push_back(id);
        if self.order.len() > REMEMBERED
            && let Some(oldest) = self.order.pop_front()
        {
            self.ids.remove(&oldest);
        }
        true
    }
}

struct Gone;

struct Tail {
    loki: Loki,
    plan: Plan,
    sent: Sent,
    /// what was written up to here was seen, but for what arrives late. never
    /// past the present, as a machine's clock can run ahead
    seen: i64,
    events: mpsc::Sender<LogEvent>,
}

type Arriving = futures_util::stream::SelectAll<futures_util::stream::BoxStream<'static, Tailed>>;

impl Tail {
    /// a tail of each query, its end told as [Tailed::Behind]
    async fn open(&self, start: i64) -> eyre::Result<Arriving> {
        let mut arriving = Arriving::new();
        // Loki has room for few tails, so one takes every level and the lines it
        // does not want are left out in [Self::send]
        for logql in self.plan.every_level() {
            let tail = self.loki.tail(&logql, start).await?;
            let ended = futures_util::stream::once(async { Tailed::Behind });
            arriving.push(tail.chain(ended).boxed());
        }
        Ok(arriving)
    }

    async fn send(&mut self, entries: Vec<Entry>) -> Result<(), Gone> {
        let mut lines = Vec::new();
        let now = now() * MS;
        for entry in entries {
            self.seen = self.seen.max(entry.ns.min(now));
            if self.sent.first(entry.id())
                && let Some(line) = entry.log_line()
                && self.plan.wants(line.level)
            {
                lines.push(line);
            }
        }
        while !lines.is_empty() {
            let rest = lines.split_off(lines.len().min(BATCH));
            let event = LogEvent::Lines { lines };
            self.events.send(event).await.map_err(|_| Gone)?;
            lines = rest;
        }
        Ok(())
    }

    /// sends what the store holds from a little before the last line seen on
    async fn catch_up(&mut self) -> Result<Result<(), Gone>, Failure> {
        let (loki, plan, now) = (self.loki.clone(), self.plan.clone(), now() * MS);
        let (from, to) = (self.seen - OVERLAP, now + OVERLAP);
        let mut walk = Walk::new(&loki, &plan, Direction::Forward, from, to);
        while !walk.done() {
            let entries = walk.step(BATCH, LOCAL).await?;
            if self.send(entries).await.is_err() {
                return Ok(Err(Gone));
            }
            self.seen = self.seen.max(walk.reached().min(now));
        }
        Ok(Ok(()))
    }

    async fn follow(&mut self, mut arriving: Arriving) -> Result<(), Gone> {
        loop {
            let mut entries = Vec::new();
            // the first line opens a batch, which the time after it closes
            let mut close = pin!(tokio::time::sleep(SILENCE));
            let ended = loop {
                tokio::select! {
                    () = self.events.closed() => return Err(Gone),
                    () = &mut close => break entries.is_empty(),
                    tailed = arriving.next() => match tailed {
                        Some(Tailed::Lines(lines)) => {
                            if entries.is_empty() && !lines.is_empty() {
                                close.as_mut().reset(Instant::now() + GATHER);
                            }
                            entries.extend(lines);
                        }
                        Some(Tailed::Alive) => if entries.is_empty() {
                            close.as_mut().reset(Instant::now() + SILENCE);
                        },
                        Some(Tailed::Behind) | None => break true,
                    }
                }
            };
            if ended {
                // what the tail left out may be older than these, so the store
                // is read from before them
                return Ok(());
            }
            entries.sort_by_key(|entry| entry.ns);
            self.send(entries).await?;
        }
    }

    async fn run(mut self, mut arriving: Option<Arriving>, mut behind: bool) {
        let mut retry = RETRY.0;
        loop {
            if let Some(arriving) = arriving.take() {
                let caught_up = match behind {
                    true => self.catch_up().await,
                    false => Ok(Ok(())),
                };
                behind = true;
                match caught_up {
                    Ok(Ok(())) => {
                        retry = RETRY.0;
                        if self.follow(arriving).await.is_err() {
                            return;
                        }
                    }
                    Ok(Err(Gone)) => return,
                    Err(failure) => warn!("a tail cannot catch up yet: {failure}"),
                }
            }
            tokio::select! {
                () = self.events.closed() => return,
                () = tokio::time::sleep(retry) => {}
            }
            retry = (retry * 2).min(RETRY.1);
            match self.open(now() * MS - OVERLAP).await {
                Ok(opened) => arriving = Some(opened),
                Err(error) => debug!("a tail is not open again yet: {error:#}"),
            }
        }
    }
}

impl Live {
    /// what arrives from now on, after whatever arrived since `after`. of the
    /// few seconds before `after` it repeats what it finds, as a line can
    /// arrive later than one written after it
    pub async fn tail(
        &self,
        query: &LogTailQuery,
    ) -> Result<impl Stream<Item = LogEvent> + Send + use<>, Refusal> {
        let plan = logs::plan(&self.registry, &query.lines)?;
        let after = query.after.as_deref().map(LineId::parse).transpose()?;
        // one buffered event at a time: a browser that reads slowly holds
        // back the reading of the store, not this server's memory
        let (events, arrived) = mpsc::channel(4);
        let now = now() * MS;
        let mut tail = Tail {
            plan,
            loki: self.loki.clone(),
            sent: Sent::default(),
            seen: after.map_or(now, |after| after.ns.clamp(now - HISTORY, now)),
            events,
        };
        if let Some(after) = after {
            tail.sent.first(after);
        }
        let open_from = if after.is_some() { now - OVERLAP } else { now };
        let arriving = tail
            .open(open_from)
            .await
            .map_err(|error| Refusal::Unavailable(format!("{error:#}")))?;
        tokio::spawn(tail.run(Some(arriving), after.is_some()));
        Ok(futures_util::stream::unfold(
            arrived,
            |mut arrived| async move { Some((arrived.recv().await?, arrived)) },
        ))
    }
}
