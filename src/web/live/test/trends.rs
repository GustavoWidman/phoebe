//! trends from made-up answers

use std::time::Duration;

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::Recorded;
use crate::web::{
    grid::Grid,
    live::{
        Live, now,
        prometheus::Range,
        promql::Named,
        tape::Tape,
        trends::{self, Answers},
    },
    query::{self, Window},
    wire::{Hostname, Ms, ServiceName, Trends},
};

const STEP: i64 = 60_000;

fn grid(first: i64, last: i64) -> Grid {
    Grid {
        from: first * STEP,
        step: STEP,
        points: (last - first + 1) as usize,
    }
}

/// a series that holds the number of each step of `grid`, over `scale`
fn series(on: &[(&str, &str)], grid: &Grid, scale: f64) -> Vec<Range> {
    let labels = on.iter().map(|(k, v)| (k.to_string(), v.to_string()));
    let at = grid.times();
    vec![Range {
        labels: labels.collect(),
        points: at
            .map(|at| (at, Some((at / STEP) as f64 / scale)))
            .collect(),
    }]
}

fn build(on: &Grid) -> Trends {
    let mail = [("service", "mail"), ("machine", "oracle-2")];
    let lavalink = [("name", "lavalink.service"), ("machine", "oracle-1")];
    let answers = Answers::from([
        (Named::Load, series(&[("machine", "lab")], on, 1.0)),
        (Named::ProbeShare, series(&mail, on, 1_000.0)),
        (Named::UnitShare, series(&lavalink, on, 10_000.0)),
    ]);
    trends::build(&Recorded::load().registry, &answers, on)
}

fn load(trends: &Trends) -> Vec<f64> {
    let lab = Hostname::from("lab");
    let lab = trends.machines.iter().find(|machine| machine.name == lab);
    lab.unwrap()
        .load
        .iter()
        .map(|value| value.unwrap())
        .collect()
}

#[test]
fn a_trend_is_each_answer_on_the_grid() {
    let trends = build(&grid(100, 104));
    assert_eq!((trends.from.0, trends.points), (100 * STEP, 5));
    assert_eq!(load(&trends), [100.0, 101.0, 102.0, 103.0, 104.0]);
    let altar = &trends.machines[0];
    assert_eq!(altar.cpu, vec![None; 5], "not measured is not zero");

    let up = |name: &str| {
        let name = ServiceName::from(name);
        let mut services = trends.services.iter();
        services.find(|service| service.name == name).unwrap().up[4]
    };
    assert_eq!(up("mail"), Some(0.104));
    // without probes, its unit speaks for it
    assert_eq!(up("lavalink"), Some(0.0104));
}

#[test]
fn a_disk_goes_on_under_another_name() {
    let on = grid(100, 105);
    let disk = |device: &str, on: &Grid| {
        let labels = [("machine", "altar"), ("device", device)];
        series(&labels, on, 1_000.0).remove(0)
    };
    let answers = Answers::from([(
        Named::Disk,
        vec![
            disk("/dev/disk1s1", &grid(100, 102)),
            disk("/dev/disk3s1", &grid(103, 105)),
        ],
    )]);
    let trends = trends::build(&Recorded::load().registry, &answers, &on);
    let altar = Hostname::from("altar");
    let altar = trends.machines.iter().find(|machine| machine.name == altar);
    let expected = [0.1, 0.101, 0.102, 0.103, 0.104, 0.105].map(Some);
    assert_eq!(altar.unwrap().disk, expected);
}

/// asks a tape for a grid, and tells which steps it had to be told
fn ask(tape: &mut Tape<Trends>, on: &Grid) -> Vec<(i64, i64)> {
    let parts = tape.missing(on, usize::MAX);
    for part in &parts {
        tape.learn(build(part));
    }
    assert_eq!(tape.on(on), build(on));
    let steps = parts
        .iter()
        .map(|part| (part.from / STEP, part.to() / STEP));
    steps.collect()
}

#[test]
fn a_tape_is_only_told_what_it_does_not_know() {
    let mut tape = Tape::default();
    assert_eq!(ask(&mut tape, &grid(100, 200)), [(100, 200)]);
    assert_eq!(ask(&mut tape, &grid(100, 200)), []);
    // time goes on, and the window moves back and out
    assert_eq!(ask(&mut tape, &grid(102, 202)), [(201, 202)]);
    assert_eq!(ask(&mut tape, &grid(50, 150)), [(50, 99)]);
    assert_eq!(ask(&mut tape, &grid(40, 210)), [(40, 49), (203, 210)]);
    // right beside what is known, and away from it
    assert_eq!(ask(&mut tape, &grid(211, 220)), [(211, 220)]);
    assert_eq!(ask(&mut tape, &grid(40, 220)), []);
    assert_eq!(ask(&mut tape, &grid(500, 600)), [(500, 600)]);
    assert_eq!(ask(&mut tape, &grid(100, 200)), [(100, 200)]);
}

#[test]
fn a_tape_forgets_what_the_window_left_behind() {
    let mut tape = Tape::default();
    ask(&mut tape, &grid(0, 239));
    for first in (0..=600).step_by(100) {
        ask(&mut tape, &grid(first, first + 239));
    }
    assert_eq!(tape.missing(&grid(600, 839), 50), []);
    assert_eq!(tape.missing(&grid(0, 239), 240).len(), 1);
}

#[test]
fn a_tape_forgets_what_can_still_change() {
    let mut tape = Tape::default();
    ask(&mut tape, &grid(100, 200));
    tape.forget(200 * STEP + 1);
    assert_eq!(tape.missing(&grid(100, 200), 50), []);
    tape.forget(199 * STEP);
    assert_eq!(ask(&mut tape, &grid(100, 201)), [(199, 201)]);
    tape.forget(50 * STEP);
    assert_eq!(ask(&mut tape, &grid(100, 201)), [(100, 201)]);
}

#[test]
fn a_long_stretch_is_told_in_parts_that_each_join_on() {
    let mut tape = Tape::<Trends>::default();
    let steps = |parts: Vec<Grid>| -> Vec<(i64, i64)> {
        let steps = parts.iter().map(|on| (on.from / STEP, on.to() / STEP));
        steps.collect()
    };
    let parts = tape.missing(&grid(100, 124), 10);
    assert_eq!(steps(parts), [(100, 109), (110, 119), (120, 124)]);
    ask(&mut tape, &grid(100, 119));
    let parts = tape.missing(&grid(85, 131), 10);
    assert_eq!(
        steps(parts.clone()),
        [(90, 99), (85, 89), (120, 129), (130, 131)]
    );
    for part in &parts {
        tape.learn(build(part));
    }
    assert_eq!(tape.on(&grid(85, 131)), build(&grid(85, 131)));
}

/// a node whose prometheus answers for the last day, and never for the time
/// before it
async fn slow_to_recall() -> std::sync::Arc<Live> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut registry = Recorded::load().registry;
    registry.ports.prometheus = listener.local_addr().unwrap().port();
    let me = registry.machine.clone();
    registry.machines.get_mut(&me).unwrap().address = "127.0.0.1".into();
    let recalled = (now() - Recorded::DAY) / 1_000;
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut head = [0; 16_384];
                loop {
                    let len = stream.read(&mut head).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&head[..len]);
                    let Some((_, start)) = request.split_once("start=") else {
                        return;
                    };
                    let start = start.split(['.', '&']).next().unwrap();
                    if start.parse::<i64>().unwrap() < recalled {
                        std::future::pending::<()>().await;
                    }
                    let body = r#"{"status":"success","data":{"resultType":"matrix","result":[]}}"#;
                    let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", body.len());
                    let _ = stream.write_all((head + body).as_bytes()).await;
                }
            });
        }
    });
    Live::new(registry, me)
}

#[tokio::test]
async fn the_last_hour_does_not_wait_for_a_reader_of_another() {
    let live = slow_to_recall().await;
    let hour = Window::Last(query::Range::Hour);
    live.trends(hour).await.unwrap();

    let at = |hours: i64| Ms(now() - hours * 3_600_000);
    let another = Window::Between(at(50), at(49));
    let reader = tokio::spawn({
        let live = live.clone();
        async move { live.trends(another).await.map(|_| ()) }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let answer = tokio::time::timeout(Duration::from_secs(2), live.trends(hour)).await;
    assert!(answer.is_ok(), "the last hour waited");
    assert!(!reader.is_finished());
}
