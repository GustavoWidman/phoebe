//! the volume of the logs, over a Loki that counts the lines it is given

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{Router, extract::Query, routing::get};
use serde_json::json;
use tokio::net::TcpListener;

use super::Recorded;
use crate::web::{
    live::{Live, now},
    query::{LogQuery, LogVolumeQuery, Range, Window},
    wire::Level,
};

const MINUTE: i64 = 60_000;

/// when each line was written, epoch milliseconds, and its level's label
type Lines = Arc<Mutex<Vec<(i64, &'static str)>>>;

/// a live source over a Loki of `lines`, none of which names a level itself,
/// and the times of the counts it was asked for, in minutes
async fn live(lines: &Lines) -> (Arc<Live>, Arc<Mutex<Vec<i64>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (counted, spans) = (lines.clone(), asked.clone());
    let answer = move |Query(query): Query<HashMap<String, String>>| async move {
        let number = |name: &str| query[name].parse::<i64>().unwrap();
        let (start, end) = (number("start") / 1_000_000, number("end") / 1_000_000);
        let step = number("step") * 1_000;
        let mut levels: BTreeMap<&str, Vec<(i64, String)>> = BTreeMap::new();
        if !query["query"].contains("| regexp ") {
            spans.lock().unwrap().push((end - start + step) / MINUTE);
            let lines = counted.lock().unwrap();
            for to in (start..=end).step_by(step as usize) {
                for level in ["info", "debug"] {
                    let within =
                        |(at, of): &&(i64, &str)| *of == level && (to - step + 1..=to).contains(at);
                    let count = lines.iter().filter(within).count();
                    if count > 0 {
                        let points = levels.entry(level).or_default();
                        points.push(((to + 1) / 1_000, count.to_string()));
                    }
                }
            }
        }
        let series = levels
            .into_iter()
            .map(|(level, values)| json!({ "metric": { "level": level }, "values": values }));
        let data = json!({ "resultType": "matrix", "result": series.collect::<Vec<_>>() });
        json!({ "status": "success", "data": data }).to_string()
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut registry = Recorded::load().registry;
    registry.ports.loki = listener.local_addr().unwrap().port();
    let me = registry.machine.clone();
    registry.machines.get_mut(&me).unwrap().address = "127.0.0.1".into();
    let app = Router::new().route("/loki/api/v1/query_range", get(answer));
    tokio::spawn(async move { axum::serve(listener, app).await });
    (Live::new(registry, me), asked)
}

fn over(range: Range, lines: LogQuery) -> LogVolumeQuery {
    LogVolumeQuery {
        lines,
        window: Window::Last(range),
    }
}

async fn others(live: &Live, query: &LogVolumeQuery) -> u32 {
    live.log_volume(query).await.unwrap().other.iter().sum()
}

#[tokio::test]
async fn a_level_leaves_the_lines_below_it_out() {
    let at = now() - 20 * MINUTE;
    let lines: Lines = Arc::new(Mutex::new(vec![(at, "debug"), (at, "debug"), (at, "info")]));
    let (live, _) = live(&lines).await;
    let least = |level| {
        let level = Some(level);
        over(
            Range::Hour,
            LogQuery {
                level,
                ..LogQuery::default()
            },
        )
    };
    assert_eq!(others(&live, &least(Level::Debug)).await, 3);
    assert_eq!(others(&live, &least(Level::Info)).await, 1);
    assert_eq!(others(&live, &least(Level::Warn)).await, 0);
}

/// lets `minutes` go by for what the source keeps
async fn later(minutes: u64) {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(minutes * 60)).await;
    tokio::time::resume();
}

#[tokio::test]
async fn lines_a_machine_sends_late_come_to_be_counted() {
    let written = now() - 3 * 60 * MINUTE;
    let lines: Lines = Arc::new(Mutex::new(vec![(written, "info")]));
    let (live, asked) = live(&lines).await;
    let day = over(Range::Day, LogQuery::default());
    let month = over(Range::Month, LogQuery::default());
    let info = over(
        Range::Day,
        LogQuery {
            level: Some(Level::Info),
            ..LogQuery::default()
        },
    );
    live.count_all().await;
    for query in [&day, &month, &info] {
        assert_eq!(others(&live, query).await, 1);
    }

    // it was cut off for three hours, and sends what it wrote
    lines.lock().unwrap().extend([(written, "info"); 50]);
    later(16).await;
    live.count_all().await;
    asked.lock().unwrap().clear();
    for _ in 0..3 {
        assert_eq!(others(&live, &day).await, 51);
    }
    let longest = asked.lock().unwrap().iter().max().copied();
    assert!(
        longest <= Some(45),
        "a reader waited for {longest:?} minutes"
    );
    assert_eq!(others(&live, &info).await, 51);

    later(60).await;
    live.count_all().await;
    assert_eq!(others(&live, &month).await, 51);
}

#[tokio::test]
async fn a_day_is_counted_again_once_in_a_while() {
    let lines: Lines = Arc::new(Mutex::new(vec![(now() - 3 * 60 * MINUTE, "info")]));
    let (live, asked) = live(&lines).await;
    live.count_all().await;
    let day = over(Range::Day, LogQuery::default());
    later(16).await;
    asked.lock().unwrap().clear();
    live.count_all().await;
    let recounted = asked
        .lock()
        .unwrap()
        .iter()
        .filter(|m| **m >= 24 * 60)
        .count();
    assert_eq!(recounted, 1, "a day is counted again once");
    live.count_all().await;
    let recounted = asked
        .lock()
        .unwrap()
        .iter()
        .filter(|m| **m >= 24 * 60)
        .count();
    assert_eq!(recounted, 1, "and not at every round");
    assert_eq!(others(&live, &day).await, 1);
}
