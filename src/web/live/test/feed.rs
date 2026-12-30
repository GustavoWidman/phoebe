//! the log routes over a Loki that misbehaves as a real one can: it closes
//! tails, leaves lines out of them, gives up on long times, stalls and restarts

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use tokio_tungstenite::tungstenite::{Message, protocol::frame::coding::CloseCode};

use super::Recorded;
use crate::web::{
    live::{Live, now},
    query::{LogAroundQuery, LogPageQuery, LogQuery, LogTailQuery, Order, Refusal, Search},
    source::Found,
    wire::{Level, LogEvent, LogLine, LogPage, Ms},
};

const MS: i64 = 1_000_000;
const HOUR: i64 = 3_600_000 * MS;

/// what the nth tail does, once it has sent the lines from its start on
#[derive(Clone, Copy)]
enum Tail {
    Closes,
    LeavesLinesOut,
    Stays,
}

/// a Loki of one stream, `lab`'s `a.service`
struct Loki {
    /// in the order written
    lines: Mutex<Vec<(i64, String)>>,
    /// the longest time it answers for
    patience: i64,
    tails: Vec<Tail>,
    opened: AtomicUsize,
    /// the code each tail its client ended was closed with, if any
    ended: Mutex<Vec<Option<CloseCode>>>,
    /// the most lines a query may read; the filter of one that names a level
    /// finds nothing but the errors
    readable: usize,
    /// how long it takes to answer
    slow: Duration,
    /// how many answers left lines out, having as many as they may
    full: AtomicUsize,
    /// takes connections and answers none
    stalled: AtomicBool,
    /// closes every connection
    down: AtomicBool,
}

impl Loki {
    async fn live(self: &Arc<Self>) -> Arc<Live> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut registry = Recorded::load().registry;
        registry.ports.loki = listener.local_addr().unwrap().port();
        let me = registry.machine.clone();
        registry.machines.get_mut(&me).unwrap().address = "127.0.0.1".into();
        let loki = self.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(loki.clone().serve(stream));
            }
        });
        Live::new(registry, me)
    }

    fn write(&self, ns: i64, line: &str) {
        self.lines.lock().unwrap().push((ns, line.to_owned()));
    }

    fn streams(lines: &[(i64, String)]) -> serde_json::Value {
        let values: Vec<_> = (lines.iter())
            .map(|(ns, line)| json!([ns.to_string(), line, {}]))
            .collect();
        json!([{ "stream": { "machine": "lab", "unit": "a.service", "level": "info" }, "values": values }])
    }

    async fn serve(self: Arc<Self>, mut stream: TcpStream) {
        if self.stalled.load(Ordering::SeqCst) {
            return std::future::pending().await;
        }
        if self.down.load(Ordering::SeqCst) {
            return;
        }
        let mut head = [0; 4_096];
        let len = stream.peek(&mut head).await.unwrap();
        let path = String::from_utf8_lossy(&head[..len])
            .split(' ')
            .nth(1)
            .unwrap()
            .to_owned();
        let query: axum::extract::Query<HashMap<String, String>> =
            axum::extract::Query::try_from_uri(&path.parse().unwrap()).unwrap();
        let number = |name: &str| query[name].parse::<i64>().unwrap();
        if path.contains("/tail?") {
            return self.tail(stream, number("start")).await;
        }
        let _ = stream.read(&mut head).await;
        if path.contains("/query?") {
            return answer(stream, Self::expression(&query["query"])).await;
        }
        tokio::time::sleep(self.slow).await;
        let (start, end) = (number("start"), number("end"));
        let mut found = self.lines.lock().unwrap().clone();
        found.retain(|(ns, _)| (start..end).contains(ns));
        if query["query"].contains("level") {
            found.retain(|(_, line)| line.starts_with("ERROR"));
        }
        let unreadable = found.len() > self.readable;
        found.sort_by_key(|(ns, _)| *ns);
        if query["direction"] == "backward" {
            found.reverse();
        }
        let limit = number("limit") as usize;
        if found.len() > limit {
            self.full.fetch_add(1, Ordering::SeqCst);
        }
        found.truncate(limit);
        let found = match end - start > self.patience || unreadable {
            true => (
                "504 Gateway Timeout",
                "context deadline exceeded".to_owned(),
            ),
            false => {
                let data = json!({ "resultType": "streams", "result": Self::streams(&found) });
                (
                    "200 OK",
                    json!({ "status": "success", "data": data }).to_string(),
                )
            }
        };
        answer(stream, found).await;
    }

    /// what it says of an expression alone: it reads no `++`
    fn expression(logql: &str) -> (&'static str, String) {
        match logql.contains("++") {
            true => (
                "400 Bad Request",
                "parse error : invalid regex in label_replace: error parsing regexp: \
                 invalid nested repetition operator: `++`\n"
                    .to_owned(),
            ),
            false => ("200 OK", "{}".to_owned()),
        }
    }

    async fn tail(self: Arc<Self>, stream: TcpStream, start: i64) {
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let nth = self.opened.fetch_add(1, Ordering::SeqCst);
        let kind = self.tails.get(nth).copied().unwrap_or(Tail::Stays);
        let mut sent = 0;
        while !self.down.load(Ordering::SeqCst) {
            let lines = self.lines.lock().unwrap().clone();
            let mut arrived = lines[sent.min(lines.len())..].to_vec();
            sent = lines.len();
            arrived.retain(|(ns, _)| *ns >= start);
            let message = match (kind, arrived.is_empty()) {
                (_, true) => None,
                (Tail::LeavesLinesOut, false) => Some(json!({
                    "streams": Self::streams(&arrived[..1]),
                    "dropped_entries": [{ "labels": {}, "timestamp": "1" }],
                })),
                (_, false) => Some(json!({ "streams": Self::streams(&arrived) })),
            };
            if let Some(message) = message {
                let text = Message::text(message.to_string());
                if socket.send(text).await.is_err() {
                    return;
                }
                if matches!(kind, Tail::Closes) {
                    let _ = socket.close(None).await;
                    return;
                }
            }
            let code = match tokio::time::timeout(Duration::from_millis(20), socket.next()).await {
                Err(_) => continue,
                Ok(Some(Ok(Message::Close(frame)))) => frame.map(|frame| frame.code),
                Ok(Some(Ok(_))) => continue,
                Ok(Some(Err(_)) | None) => None,
            };
            self.ended.lock().unwrap().push(code);
            return;
        }
    }
}

async fn answer(mut stream: TcpStream, (status, body): (&str, String)) {
    let answer = format!(
        "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(answer.as_bytes()).await;
}

fn loki(patience: i64, tails: Vec<Tail>) -> Arc<Loki> {
    Arc::new(Loki {
        lines: Mutex::default(),
        patience,
        tails,
        opened: AtomicUsize::new(0),
        ended: Mutex::default(),
        readable: usize::MAX,
        slow: Duration::ZERO,
        full: AtomicUsize::new(0),
        stalled: AtomicBool::new(false),
        down: AtomicBool::new(false),
    })
}

async fn page(live: &Live, limit: usize, before: Option<String>) -> LogPage {
    live.logs(&LogPageQuery {
        lines: LogQuery::default(),
        from: None,
        to: None,
        before,
        order: Order::Newest,
        limit,
    })
    .await
    .unwrap()
}

/// the first lines from `from`, epoch nanoseconds, on
async fn ahead(live: &Live, from: i64, limit: usize) -> LogPage {
    live.logs(&LogPageQuery {
        lines: LogQuery::default(),
        from: Some(Ms(from / MS)),
        to: None,
        before: None,
        order: Order::Oldest,
        limit,
    })
    .await
    .unwrap()
}

/// the first `most` lines of the last day from one of its ends
async fn find(live: &Live, order: Order, most: usize, patience: Duration) -> Found {
    let time = (Some(Ms(now() - 24 * 3_600_000)), None);
    live.find(&LogQuery::default(), time, order, most, patience)
        .await
        .unwrap()
}

fn texts(lines: &[LogLine]) -> Vec<&str> {
    lines.iter().map(|line| line.text.as_str()).collect()
}

/// the texts of the first `count` lines a tail sends
async fn first(tail: impl futures_util::Stream<Item = LogEvent>, count: usize) -> Vec<String> {
    let mut tail = std::pin::pin!(tail);
    let mut sent = Vec::new();
    while sent.len() < count {
        let event = tokio::time::timeout(Duration::from_secs(10), tail.next()).await;
        let Ok(Some(LogEvent::Lines { lines })) = event else {
            panic!("the tail stops after {sent:?}");
        };
        sent.extend(lines.into_iter().map(|line| line.text));
    }
    sent
}

#[tokio::test]
async fn a_tail_misses_nothing_when_loki_closes_it_or_leaves_lines_out() {
    let loki = loki(i64::MAX, vec![Tail::Closes, Tail::LeavesLinesOut]);
    let live = loki.live().await;
    let start = now() * MS - 2_000 * MS;
    loki.write(start, "on the page");
    loki.write(start + 1, "before the tail");
    let after = page(&live, 2, None).await.lines[1].id.clone();

    let tail = live
        .tail(&LogTailQuery {
            lines: LogQuery::default(),
            after: Some(after),
        })
        .await
        .unwrap();
    let writer = {
        let loki = loki.clone();
        tokio::spawn(async move {
            for n in 0..40 {
                loki.write(now() * MS, &format!("line {n}"));
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
    };
    let sent = first(tail, 41).await;
    writer.await.unwrap();
    let written: Vec<String> = std::iter::once("before the tail".to_owned())
        .chain((0..40).map(|n| format!("line {n}")))
        .collect();
    assert_eq!(sent, written, "each once, in order");
    assert!(loki.opened.load(Ordering::SeqCst) >= 3);
}

#[tokio::test]
async fn a_tail_sends_a_line_that_arrives_after_later_ones() {
    let loki = loki(i64::MAX, Vec::new());
    let live = loki.live().await;
    let start = now() * MS - 1_000 * MS;
    loki.write(start, "prompt");
    let after = page(&live, 1, None).await.lines[0].id.clone();
    // its machine sent it only once the page was built
    loki.write(start - 700 * MS, "slow");
    let tail = live
        .tail(&LogTailQuery {
            lines: LogQuery::default(),
            after: Some(after),
        })
        .await
        .unwrap();
    assert_eq!(first(tail, 1).await, ["slow"]);
}

#[tokio::test]
async fn a_tail_of_errors_does_not_wait_for_the_other_lines_since_the_last() {
    let mut loki = loki(i64::MAX, Vec::new());
    Arc::get_mut(&mut loki).unwrap().readable = 100;
    let live = loki.live().await;
    let start = now() * MS - HOUR;
    loki.write(start, "ERROR seen");
    let after = page(&live, 1, None).await.lines[0].id.clone();
    for n in 1..=1_000 {
        loki.write(start + n * 1_000 * MS, "all is well");
    }
    loki.write(now() * MS - 10_000 * MS, "ERROR missed");
    let query = LogTailQuery {
        lines: LogQuery {
            level: Some(Level::Error),
            ..LogQuery::default()
        },
        after: Some(after),
    };
    let tail = live.tail(&query).await.unwrap();
    assert_eq!(first(tail, 1).await, ["missed"]);
}

#[tokio::test]
async fn a_tail_catches_up_on_a_time_too_long_for_loki() {
    let loki = loki(HOUR, Vec::new());
    let live = loki.live().await;
    let start = now() * MS;
    loki.write(start - 5 * HOUR, "seen");
    let after = page(&live, 1, None).await.lines[0].id.clone();
    loki.write(start - 2 * HOUR, "missed");
    let query = LogTailQuery {
        after: Some(after),
        ..LogTailQuery::default()
    };
    let tail = live.tail(&query).await.unwrap();
    assert_eq!(first(tail, 1).await, ["missed"]);
}

#[tokio::test]
async fn a_line_from_the_future_does_not_hide_those_of_an_outage() {
    let loki = loki(i64::MAX, Vec::new());
    let live = loki.live().await;
    let mut tail = Box::pin(live.tail(&LogTailQuery::default()).await.unwrap());
    loki.write(now() * MS + 40_000 * MS, "a clock 40 s ahead");
    assert_eq!(first(&mut tail, 1).await, ["a clock 40 s ahead"]);

    loki.down.store(true, Ordering::SeqCst);
    // older than what the tail opens on when Loki is back
    loki.write(now() * MS - 4_500 * MS, "during the outage");
    tokio::time::sleep(Duration::from_millis(700)).await;
    loki.down.store(false, Ordering::SeqCst);
    assert_eq!(first(&mut tail, 1).await, ["during the outage"]);
}

#[tokio::test]
async fn a_tail_nobody_reads_any_more_is_closed_as_one_that_went_well() {
    let loki = loki(i64::MAX, Vec::new());
    let live = loki.live().await;
    let mut tail = Box::pin(live.tail(&LogTailQuery::default()).await.unwrap());
    loki.write(now() * MS, "read");
    assert_eq!(first(&mut tail, 1).await, ["read"]);
    assert!(loki.ended.lock().unwrap().is_empty());

    drop(tail);
    let ended = async {
        while loki.ended.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(10), ended).await;
    ended.expect("the tail ends");
    assert_eq!(*loki.ended.lock().unwrap(), [Some(CloseCode::Normal)]);
}

/// with no answer to wait for, time passes at once
#[tokio::test(start_paused = true)]
async fn a_tail_is_not_waited_for_when_loki_stalls() {
    let loki = loki(i64::MAX, Vec::new());
    loki.stalled.store(true, Ordering::SeqCst);
    let live = loki.live().await;
    let query = LogTailQuery::default();
    let opened = tokio::time::timeout(Duration::from_secs(15), live.tail(&query)).await;
    let refused = opened.expect("an answer").err();
    assert!(
        matches!(refused, Some(Refusal::Unavailable(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_page_never_ends_within_a_moment() {
    let loki = loki(i64::MAX, Vec::new());
    let live = loki.live().await;
    let start = now() * MS - HOUR;
    for (at, line) in [
        (1, "a"),
        (2, "b1"),
        (2, "b2"),
        (2, "b3"),
        (3, "c"),
        (4, "d"),
    ] {
        loki.write(start + at, line);
    }
    let first = page(&live, 3, None).await;
    assert_eq!(texts(&first.lines), ["d", "c"]);
    // more lines in one moment than a page takes are a page of their own,
    // the last written first
    let second = page(&live, 2, first.before).await;
    assert_eq!(texts(&second.lines), ["b3", "b2", "b1"]);
    let third = page(&live, 2, second.before).await;
    assert_eq!(texts(&third.lines), ["a"]);
    assert_eq!(third.before, None);
}

/// more lines in a moment than Loki was first asked for
#[tokio::test]
async fn a_crowded_moment_is_read_whole() {
    let loki = loki(i64::MAX, Vec::new());
    let live = loki.live().await;
    let start = now() * MS - HOUR;
    loki.write(start - 1, "older");
    for n in 0..200 {
        loki.write(start, &format!("line {n}"));
    }
    let crowd = page(&live, 10, None).await;
    assert_eq!(crowd.lines.len(), 200);
    assert_eq!(crowd.lines[0].text, "line 199");
    assert_eq!(texts(&page(&live, 10, crowd.before).await.lines), ["older"]);
}

#[tokio::test]
async fn lines_left_out_do_not_end_a_page() {
    let loki = loki(i64::MAX, Vec::new());
    let live = loki.live().await;
    let start = now() * MS - HOUR;
    loki.write(start, "found");
    for n in 1..=300 {
        loki.write(start + n, "");
    }
    let page = page(&live, 5, None).await;
    assert_eq!(texts(&page.lines), ["found"]);
    assert!(page.searched_to < Ms(start / MS - 24 * 3_600_000));
}

/// Loki logs an error for some of the answers it cuts off
#[tokio::test]
async fn a_long_stretch_is_read_whole_without_filling_an_answer() {
    let loki = loki(i64::MAX, Vec::new());
    let live = loki.live().await;
    let patience = Duration::from_secs(60);
    let begun = now() * MS - 20 * HOUR;
    let steady: Vec<String> = (0..20_000).map(|n| format!("line {n}")).collect();
    for (at, line) in (0..).zip(&steady) {
        loki.write(begun + at * 3_000 * MS, line);
    }

    let newest = find(&live, Order::Newest, 50_000, patience).await;
    assert!(newest.lines.iter().rev().map(|line| &line.text).eq(&steady));
    assert!(!newest.more && newest.stopped.is_none());
    assert!(newest.reached <= Ms(begun / MS));
    let oldest = find(&live, Order::Oldest, 50_000, patience).await;
    assert!(oldest.lines.iter().map(|line| &line.text).eq(&steady));
    assert!(!oldest.more && oldest.stopped.is_none());

    let some = find(&live, Order::Newest, 7_000, patience).await;
    assert_eq!(some.lines[..], newest.lines[..7_000]);
    assert_eq!(some.reached, some.lines[6_999].at);
    assert!(some.more && some.stopped.is_none());
    assert_eq!(loki.full.load(Ordering::SeqCst), 0);

    // a burst nothing announced does fill one, which loses none of it
    for n in 0..20_000 {
        loki.write(begun + 8 * HOUR + n * MS, &format!("burst {n}"));
    }
    for order in [Order::Newest, Order::Oldest] {
        let mut ids: Vec<String> = (find(&live, order, 50_000, patience).await.lines)
            .into_iter()
            .map(|line| line.id)
            .collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 40_000);
    }
}

#[tokio::test]
async fn a_stretch_too_long_for_the_patience_is_whole_as_far_as_it_goes() {
    let mut loki = loki(i64::MAX, Vec::new());
    Arc::get_mut(&mut loki).unwrap().slow = Duration::from_millis(100);
    let live = loki.live().await;
    let begun = now() * MS - 23 * HOUR;
    for n in 0..23 * 3_600 {
        loki.write(begun + n * 1_000 * MS, &format!("line {n}"));
    }
    let found = find(&live, Order::Newest, 100_000, Duration::from_millis(1_500)).await;
    assert_eq!(found.stopped.as_deref(), Some("1.5 s were over"));
    assert!(found.more);
    let read = found.lines.len() as i64;
    let written = (now() - found.reached.0) / 1_000;
    assert!(
        read > 1_000 && (written - read).abs() < 5,
        "{read} of {written}"
    );
}

#[tokio::test]
async fn a_time_loki_gives_up_on_is_split() {
    let loki = loki(2 * HOUR, Vec::new());
    let live = loki.live().await;
    let start = now() * MS - 5 * HOUR;
    loki.write(start, "far back");
    let page = page(&live, 5, None).await;
    assert_eq!(texts(&page.lines), ["far back"]);

    // as is the time after a moment, and that around a line
    loki.write(start + 1, "written next");
    loki.write(start + 3 * HOUR, "later");
    let after = ahead(&live, start, 5).await;
    assert_eq!(texts(&after.lines), ["later", "written next", "far back"]);
    assert!(after.searched_to > Ms(now()), "nothing is left");
    let context = live
        .logs_around(&LogAroundQuery {
            id: after.lines[1].id.clone(),
            machine: "lab".into(),
            unit: "a.service".into(),
            n: 5,
        })
        .await
        .unwrap();
    assert_eq!(texts(&context.newer), ["later"]);
    assert_eq!(texts(&context.older), ["far back"]);

    // one that gives up on everything is a store that does not answer
    let gone = self::loki(0, Vec::new()).live().await;
    let refused = gone
        .logs(&LogPageQuery {
            lines: LogQuery::default(),
            from: None,
            to: None,
            before: None,
            order: Order::Newest,
            limit: 5,
        })
        .await;
    assert!(
        matches!(refused, Err(Refusal::Unavailable(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_search_ahead_that_stops_short_says_how_far_it_got() {
    let mut loki = loki(i64::MAX, Vec::new());
    Arc::get_mut(&mut loki).unwrap().slow = Duration::from_millis(400);
    let live = loki.live().await;
    let moment = now() * MS - 72 * HOUR;
    let line = now() * MS - HOUR;
    loki.write(line, "far ahead");

    let mut from = moment;
    let found = loop {
        let page = ahead(&live, from, 5).await;
        if !page.lines.is_empty() {
            break page;
        }
        let reached = page.searched_to.0 * MS;
        assert!((from + 1..=line).contains(&reached), "{reached}");
        from = reached;
    };
    assert!(from > moment, "the first page stops short of the line");
    assert_eq!(texts(&found.lines), ["far ahead"]);
}

/// with no answer to wait for, time passes at once
#[tokio::test(start_paused = true)]
async fn a_page_gives_up_on_a_stalled_loki_once() {
    let loki = loki(i64::MAX, Vec::new());
    loki.stalled.store(true, Ordering::SeqCst);
    let live = loki.live().await;
    let query = LogPageQuery {
        lines: LogQuery::default(),
        from: None,
        to: None,
        before: None,
        order: Order::Newest,
        limit: 5,
    };
    let asked = tokio::time::timeout(Duration::from_secs(11), live.logs(&query)).await;
    let refused = asked.expect("an answer");
    assert!(
        matches!(refused, Err(Refusal::Unavailable(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_line_is_shown_among_those_around_it() {
    let loki = loki(i64::MAX, Vec::new());
    let live = loki.live().await;
    let start = now() * MS - 30 * HOUR;
    // a minute apart, two at a time
    for n in 0..100 {
        loki.write(start + n / 2 * 60_000 * MS, &format!("line {n}"));
    }
    let all = page(&live, 100, None).await;
    let line = all
        .lines
        .iter()
        .find(|line| line.text == "line 40")
        .unwrap();
    let around = |id: String| LogAroundQuery {
        id,
        machine: "lab".into(),
        unit: "a.service".into(),
        n: 3,
    };
    let context = live.logs_around(&around(line.id.clone())).await.unwrap();
    assert_eq!(texts(&context.newer), ["line 43", "line 42", "line 41"]);
    assert_eq!(context.line, *line);
    assert_eq!(texts(&context.older), ["line 39", "line 38", "line 37"]);

    let missing = live
        .logs_around(&around(format!("{}-{:016x}", start, 7)))
        .await;
    assert!(matches!(missing, Err(Refusal::Missing(_))));
}

#[tokio::test]
async fn an_expression_loki_cannot_read_is_refused_with_its_reason() {
    let live = loki(30 * 24 * HOUR, Vec::new()).live().await;
    let lines = |q: &str| LogQuery {
        q: Search::parse(q).unwrap(),
        ..LogQuery::default()
    };
    let ask = async |q: &str| {
        live.logs(&LogPageQuery {
            lines: lines(q),
            from: None,
            to: None,
            before: None,
            order: Order::Newest,
            limit: 10,
        })
        .await
    };
    let refused = |answer: Result<LogPage, Refusal>| match answer {
        Err(Refusal::Invalid(reason)) => reason,
        answer => panic!("not refused: {answer:?}"),
    };
    let expected = "/c++/ is not a regular expression loki can read: \
                    invalid nested repetition operator: `++`";
    assert_eq!(refused(ask("a /c++/").await), expected);
    let query = LogTailQuery {
        lines: lines("/c++/"),
        after: None,
    };
    let tail = live.tail(&query).await.map(|_| LogPage {
        lines: Vec::new(),
        before: None,
        searched_to: Ms(0),
    });
    assert_eq!(refused(tail), expected);
    assert!(ask(r"/c\+\+/ c++").await.is_ok());
}
