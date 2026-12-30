//! the log routes against a real node's Loki, as a browser asks for them:
//!
//! ```text
//! PHOEBE_STORE=/etc/phoebe/fleet.json cargo test --release real_store -- --ignored --nocapture
//! ```
//!
//! prints how long each kind of question takes, and checks what holds
//! whatever the lines are

use std::{collections::HashSet, path::Path, time::Instant};

use futures_util::StreamExt;

use crate::web::{
    live::{Live, now, registry::Registry},
    query::*,
    wire::*,
};

fn page(query: &str) -> LogPageQuery {
    axum::extract::Query::try_from_uri(&format!("/?{query}").parse().unwrap())
        .unwrap()
        .0
}

fn live() -> std::sync::Arc<Live> {
    let fleet = std::env::var("PHOEBE_STORE").expect("PHOEBE_STORE names a registry");
    let registry = Registry::load(Path::new(&fleet)).unwrap();
    let node = registry.machine.clone();
    Live::new(registry, node)
}

#[tokio::test]
#[ignore = "asks a real node; set PHOEBE_STORE to its registry"]
async fn real_store_pages() {
    let live = live();
    for query in [
        "",
        "limit=1000",
        "level=warn",
        "level=error",
        "level=info",
        "machine=lab&unit=loki.service",
        "machine=altar&unit=/var/log/coeusd.log",
        "unit=org.nixos.coeusd",
        "machine=oracle-1&unit=niks3.service",
        "machine=oracle-2&unit=tailscale-proxy.service",
        "q=error+-loki",
        "q=/time(d|out)+out/",
        "q=zqxjkvv",
        "q=zqxjkvv&level=warn",
        "machine=!altar&unit=!tailscaled.service",
    ] {
        let mut took = Vec::new();
        let mut found = None;
        for _ in 0..3 {
            let begun = Instant::now();
            found = Some(live.logs(&page(query)).await.unwrap());
            took.push(begun.elapsed().as_millis());
        }
        let found = found.unwrap();
        println!(
            "{query:48} {took:?} ms, {} lines, back {:.1} h, more: {}",
            found.lines.len(),
            (now() - found.searched_to.0) as f64 / 3.6e6,
            found.before.is_some(),
        );
        assert!(found.lines.windows(2).all(|pair| pair[0].at >= pair[1].at));
    }
    for q in ["q=/\\p{Greek}x/", "q=/(?x)a/"] {
        println!(
            "{q}: {:?}",
            live.logs(&page(q)).await.map(|page| page.lines.len())
        );
    }
}

/// small pages hold just the lines one large page does
#[tokio::test]
#[ignore = "asks a real node; set PHOEBE_STORE to its registry"]
async fn real_store_pages_join() {
    let live = live();
    let to = now() - 60_000;
    for filter in [
        "",
        "&level=warn",
        "&machine=oracle-1",
        "&machine=lab&unit=nix-daemon.service",
    ] {
        let whole = live
            .logs(&page(&format!("to={to}&limit=1000{filter}")))
            .await
            .unwrap();
        let mut joined: Vec<LogLine> = Vec::new();
        let mut before = String::new();
        while joined.len() < whole.lines.len() {
            let next = live
                .logs(&page(&format!("to={to}&limit=37{filter}{before}")))
                .await
                .unwrap();
            joined.extend(next.lines);
            match next.before {
                Some(at) => before = format!("&before={at}"),
                None => break,
            }
        }
        joined.truncate(whole.lines.len());
        // Loki gives the lines of one moment in an order that can differ from
        // one answer to the next
        let moments = |lines: &[LogLine]| {
            let mut ids: Vec<String> = lines.iter().map(|line| line.id.clone()).collect();
            ids.sort();
            ids
        };
        assert_eq!(moments(&joined), moments(&whole.lines), "{filter}");
        let moved = joined.iter().zip(&whole.lines).filter(|(a, b)| a != b);
        println!("{filter:40} {} lines in another order", moved.count());
        assert_eq!(joined.len(), whole.lines.len(), "{filter}");
        let ids: HashSet<&str> = joined.iter().map(|line| line.id.as_str()).collect();
        assert_eq!(ids.len(), joined.len(), "{filter}");

        // a line is found again among its unit's
        let line = &joined[joined.len() / 2];
        let begun = Instant::now();
        let context = live
            .logs_around(&LogAroundQuery {
                id: line.id.clone(),
                machine: line.machine.clone(),
                unit: line.unit.clone(),
                n: 40,
            })
            .await
            .unwrap();
        println!(
            "{filter:40} joined {}, around {:?}",
            joined.len(),
            begun.elapsed()
        );
        assert_eq!(context.line, *line);
        assert_eq!(context.older.len(), 40);
        let around: Vec<&LogLine> = (context.newer.iter())
            .chain([&context.line])
            .chain(&context.older)
            .collect();
        assert!(around.windows(2).all(|pair| pair[0].at >= pair[1].at));
        // the unit's own page holds the same lines
        let query = format!(
            "machine={}&unit={}&limit=120&to={}",
            line.machine,
            line.unit,
            around[0].at.0 + 1
        );
        let own: Vec<String> = live
            .logs(&page(&query))
            .await
            .unwrap()
            .lines
            .into_iter()
            .map(|l| l.id)
            .collect();
        let own: HashSet<&String> = own.iter().collect();
        // but for the moment the two may end in differently
        let last = around[around.len() - 1].at;
        for line in around.iter().filter(|line| line.at > last) {
            assert!(own.contains(&line.id), "{line:?}");
        }
    }
}

#[tokio::test]
#[ignore = "asks a real node; set PHOEBE_STORE to its registry"]
async fn real_store_volumes() {
    let live = live();
    let to = now() - 60_000;
    let sum = |counts: &[u32]| counts.iter().map(|n| u64::from(*n)).sum::<u64>();
    for (hours, filter) in [
        (1, ""),
        (1, "&q=error"),
        (24, ""),
        (24, "&q=error"),
        (24, "&machine=lab"),
        (24, "&level=error"),
        (168, ""),
        (168, "&q=error"),
    ] {
        let from = to - hours * 3_600_000;
        let query: axum::extract::Query<LogVolumeQuery> = axum::extract::Query::try_from_uri(
            &format!("/?from={from}&to={to}{filter}").parse().unwrap(),
        )
        .unwrap();
        let mut took = Vec::new();
        let mut volume = None;
        for _ in 0..if hours > 24 { 1 } else { 3 } {
            let begun = Instant::now();
            volume = Some(live.log_volume(&query).await.unwrap());
            took.push(begun.elapsed().as_millis());
        }
        let volume = volume.unwrap();
        println!(
            "{hours:4} h {filter:16} {took:?} ms, {} steps, {} errors, {} warnings, {} others",
            volume.error.len(),
            sum(&volume.error),
            sum(&volume.warn),
            sum(&volume.other)
        );
    }

    // against what pages hold, line by line
    let (from, to) = (to - 1_800_000, to);
    let query = format!("from={from}&to={to}&limit=1000");
    let mut counted = [0u64; 3];
    let mut before = String::new();
    loop {
        let next = live.logs(&page(&format!("{query}{before}"))).await.unwrap();
        for line in &next.lines {
            counted[(line.level as usize).min(2)] += 1;
        }
        match next.before {
            Some(at) => before = format!("&before={at}"),
            None => break,
        }
    }
    let begun = Instant::now();
    let sources = live.log_sources().await.unwrap();
    println!("{} sources, {:?}", sources.len(), begun.elapsed());
    println!("read over half an hour: {counted:?}");
    let volume = live
        .log_volume(&LogVolumeQuery {
            lines: LogQuery::default(),
            window: Window::Between(Ms(from.div_euclid(15_000) * 15_000), Ms(to)),
        })
        .await
        .unwrap();
    println!(
        "counted: [{}, {}, {}]",
        sum(&volume.error),
        sum(&volume.warn),
        sum(&volume.other)
    );
}

/// a page, the tail that follows it and a later page hold the same lines
#[tokio::test]
#[ignore = "asks a real node; set PHOEBE_STORE to its registry"]
async fn real_store_tail_joins_its_page() {
    let live = live();
    let first = live.logs(&page("limit=200")).await.unwrap();
    // lines arrive between the page and the tail
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let mut tail = Box::pin(
        live.tail(&LogTailQuery {
            lines: LogQuery::default(),
            after: Some(first.lines[0].id.clone()),
        })
        .await
        .unwrap(),
    );
    let mut ids: HashSet<String> = first.lines.iter().map(|line| line.id.clone()).collect();
    let paged = ids.len();
    let (mut events, mut repeated, mut own) = (0, 0, HashSet::new());
    let end = tokio::time::Instant::now() + std::time::Duration::from_secs(25);
    while let Ok(Some(LogEvent::Lines { lines })) = tokio::time::timeout_at(end, tail.next()).await
    {
        events += 1;
        assert!(lines.windows(2).all(|pair| pair[0].at <= pair[1].at));
        for line in lines {
            assert!(own.insert(line.id.clone()), "sent twice: {line:?}");
            repeated += usize::from(!ids.insert(line.id));
        }
    }
    println!(
        "{paged} on the page, {} from the tail in {events} events, {repeated} of them on the page",
        own.len()
    );
    let from = first.lines.last().unwrap().at.0 + 1;
    // what machines had time to send
    let to = now() - 8_000;
    let mut missing = 0;
    let mut before = String::new();
    loop {
        let query = format!("from={from}&to={to}&limit=1000{before}");
        let next = live.logs(&page(&query)).await.unwrap();
        for line in next.lines {
            if !ids.contains(&line.id) {
                missing += 1;
                println!("missing: {} {} {:?}", line.machine, line.unit, line.at);
            }
        }
        match next.before {
            Some(at) => before = format!("&before={at}"),
            None => break,
        }
    }
    assert_eq!(missing, 0);
}
