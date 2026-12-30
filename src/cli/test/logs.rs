use std::{ops::ControlFlow, time::Duration};

use serde_json::Value;

use super::{command, fleet, json, refuses, says, zone};
use crate::{
    cli::{Answer as _, Command, logs},
    web::source::Source,
};

fn ask(line: &str) -> logs::Ask {
    match command(line) {
        Command::Logs(ask) => ask,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn the_newest_lines_of_all_come_with_the_command_for_the_older_ones() {
    let expected = "\
the fleet from 2026-11-25 15:41:36 to 15:42:00 (-03:00): the newest 5 lines, seen from lab
15:41:36 I oracle-2/upstreamer.service  GET / 200 1ms host=r3dlust.com
15:41:38 I lab/taproot.service  sync ok, 0 changes  source=sync.go:88
15:41:40 W oracle-1/rocky-bot.service  lavalink node 'main' unreachable: connection refused 127.0.0.1:2333
15:41:57 I oracle-2/upstreamer.service  GET / 200 1ms host=r3dlust.com
15:41:59 I oracle-2/rspamd.service  scanned message, score 0.6/15, action no action
older lines: phoebe logs --until 2026-11-25T15:41:36.684-03:00 -n 5
";
    assert_eq!(says("logs -n 5").await.unwrap(), expected);
}

#[tokio::test]
async fn a_record_is_one_thing_and_its_repeats_are_told_once() {
    let expected = "\
oracle-1 from 2026-11-25 14:57:00 to 14:57:10 (-03:00): 8 lines, seen from lab
14:57:03 E lavalink.service  java.lang.OutOfMemoryError: Java heap space
  \tat java.base/java.util.Arrays.copyOf(Arrays.java:3537)
  \tat lavalink.server.player.AudioLoader.load(AudioLoader.kt:61)
  Caused by: java.io.IOException: track buffer full
  \tat com.sedmelluq.discord.lavaplayer.tools.io.MessageInput.next(MessageInput.java:44)
  \t... 12 more
14:57:03 E systemd  lavalink.service: Main process exited, code=exited, status=1/FAILURE
14:57:08 W systemd  lavalink.service: Scheduled restart job, restart counter is at 1.
";
    let line = "logs oracle-1 --since 14:57 --until 14:57:10 --level warn";
    assert_eq!(says(line).await.unwrap(), expected);

    let expected = "\
oracle-1/lavalink from 2026-11-25 14:57:00 to 15:00:00 (-03:00): 30 lines, seen from lab
14:57:03 E java.lang.OutOfMemoryError: Java heap space  (x5 until 14:58:25)
  \tat java.base/java.util.Arrays.copyOf(Arrays.java:3537)
  \tat lavalink.server.player.AudioLoader.load(AudioLoader.kt:61)
  Caused by: java.io.IOException: track buffer full
  \tat com.sedmelluq.discord.lavaplayer.tools.io.MessageInput.next(MessageInput.java:44)
  \t... 12 more
";
    let line = "logs lavalink --since 14:57 --until 15:00";
    assert_eq!(says(line).await.unwrap(), expected);
}

#[tokio::test]
async fn a_day_is_told_where_it_begins() {
    let expected = "\
oracle-2 from 2026-11-24 23:59:00 to 2026-11-25 00:01:00 (-03:00): 7 lines, seen from lab
23:59:08 I upstreamer.service  GET / 200 1ms host=r3dlust.com
23:59:30 I copyparty.service  GET /pub/ 200 from 100.88.1.4
23:59:42 I upstreamer.service  GET / 200 1ms host=r3dlust.com
23:59:48 I adguardhome.service  dns: 462 queries in the last minute, 16% blocked
23:59:57 I postfix.service  connect from mail-ej1-f41.google.com[209.85.218.41]
2026-11-25
00:00:17 I dovecot.service  imap-login: Login: user=<me>, method=PLAIN, TLS
00:00:47 I adguardhome.service  dns: 482 queries in the last minute, 18% blocked
";
    let answer = says("logs oracle-2 --since '2026-11-24 23:59' --until 2026-11-25T00:01")
        .await
        .unwrap();
    assert_eq!(answer, expected);
}

#[tokio::test]
async fn lines_around_a_moment_are_from_both_sides_of_it() {
    let expected = "\
lab from 2026-11-25 14:55:02 to 14:57:31 (-03:00): 6 lines around 14:57:00, seen from lab
14:55:02 I nfs-server.service  client 100.119.88.94 renewed its lease
14:55:36 D coeusd.service  poll: generation 26.05.20261125 is current
14:55:43 I nix-daemon.service  building '/nix/store/zn32wy-ferrisync-0.9.2.drv'
14:57:04 I ferrisync-bench.service  run 14/30 iter 4: 1.42 GiB/s, p99 4.1 ms
14:57:12 D coeusd.service  poll: generation 26.05.20261125 is current
14:57:31 I netbird.service  peer altar connected, relayed=false
more lines: phoebe logs lab --around 2026-11-25T14:57:00-03:00 -n 100
";
    let answer = says("logs lab --around 14:57 -n 6").await.unwrap();
    assert_eq!(answer, expected);
    // nothing is written yet after the present
    let answer = json("logs lab --around 15:41:59 -n 200").await;
    let lines = answer["lines"].as_array().unwrap();
    assert!((100..110).contains(&lines.len()), "{}", lines.len());
    assert_eq!(answer["to"], answer["at"]);
}

#[tokio::test]
async fn no_lines_is_an_answer_only_about_what_is_there() {
    let expected = "\
norn from 2026-11-18 15:42:00 to 2026-11-25 15:42:00 (-03:00): no lines, seen from lab
in the last 24 h it wrote no lines
";
    assert_eq!(says("logs norn").await.unwrap(), expected);
    let expected = "\
lab/coeusd from 2026-11-25 14:42:00 to 15:42:00 (-03:00): no lines, seen from lab
in the last 24 h it wrote 691 lines
";
    let line = "logs lab/coeusd -g zebra --since 1h";
    assert_eq!(says(line).await.unwrap(), expected);
    assert_eq!(
        refuses("logs lavalnk").await,
        r#"no unit "lavalnk" wrote in the last 24 h; close to it: lavalink, lavalink.service"#
    );
}

#[tokio::test]
async fn a_search_that_stopped_says_so_and_how_to_go_on() {
    let ask = ask("logs lab/coeusd -g '\"is current\" -zebra' -n 3000");
    let answer = logs::within(&fleet(0.0), &ask, &zone(), Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(answer.lines.len(), 1_000);
    let text = answer.text(&zone());
    let (_, end) = text.split_at(text.find("it looked").unwrap());
    let expected = "\
it looked no further: 0 s were over
older lines: phoebe logs lab/coeusd --grep '\"is current\" -zebra' --until 2026-11-24T04:51:47.101-03:00 -n 3000
";
    assert_eq!(end, expected);
}

/// the command for the older lines is taken until there are none
#[tokio::test]
async fn the_older_lines_are_all_of_them() {
    let ids = |answer: &serde_json::Value| -> Vec<String> {
        let lines = answer["lines"].as_array().unwrap().iter();
        lines
            .map(|line| line["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let whole = ids(&json("logs oracle-1 -l warn --since 14:50 --until 15:10 -n 900").await);
    assert!(whole.len() > 40);
    // the five lines of a trace are of one moment, which two do not get past
    for n in [2, 7] {
        let mut line = format!("logs oracle-1 -l warn --since 14:50 --until 15:10 -n {n} --json");
        let mut read = Vec::new();
        loop {
            let answer = json(&line).await;
            read.extend(ids(&answer));
            match answer["rest"].as_str() {
                Some(rest) => line = rest.strip_prefix("phoebe ").unwrap().to_owned(),
                None => break,
            }
        }
        read.sort();
        read.dedup();
        let mut whole = whole.clone();
        whole.sort();
        assert_eq!(read, whole);
    }
}

#[tokio::test]
async fn a_long_line_is_cut_and_works_no_terminal() {
    let ask = ask("logs lab/taproot -n 2");
    let mut answer = logs::ask(&fleet(0.0), &ask, &zone()).await.unwrap();
    answer.lines[0].text = format!("\u{1b}[2J{}\nsecond", "é".repeat(500));
    answer.lines[1].fields = vec![("path".into(), "a b".into()), ("empty".into(), "".into())];
    let text = crate::cli::shown(&answer, false, &zone());
    let lines: Vec<&str> = text.lines().skip(1).collect();
    assert_eq!(lines[0], format!("15:41:34 I [2J{}… +130", "é".repeat(396)));
    assert_eq!(
        lines[1],
        r#"15:41:38 I sync ok, 0 changes  path="a b" empty="""#
    );
    assert_eq!(
        lines[2],
        "1 line cut at 400 characters; --full prints them whole"
    );
    answer.full = true;
    let text = crate::cli::shown(&answer, false, &zone());
    let lines: Vec<&str> = text.lines().skip(1).collect();
    assert_eq!(lines[1], "  second  source=sync.go:88");
}

/// what `phoebe <line>` prints until the time to follow for is over, the clock
/// moved on by a minute after the first of it
async fn follows(line: &str, enough: usize) -> Vec<String> {
    let source = fleet(0.0);
    let ask = ask(line);
    let mut parts = Vec::new();
    logs::follow(&source, &ask, &zone(), |text| {
        parts.push(text.to_owned());
        if let Source::Fixture(fixture) = &source {
            fixture.seek(Some(60.0), 0.0);
        }
        Ok(match parts.len() < enough {
            true => ControlFlow::Continue(()),
            false => ControlFlow::Break(()),
        })
    })
    .await
    .unwrap();
    parts
}

#[tokio::test(start_paused = true)]
async fn lines_are_followed_as_they_arrive() {
    let parts = follows("logs oracle-2 -n 1 -f --for 10s", 9).await;
    let expected = [
        "\
oracle-2 from 2026-11-25 15:41:59 to 15:42:00 (-03:00): the newest 1 line, seen from lab
15:41:59 I rspamd.service  scanned message, score 0.6/15, action no action
older lines: phoebe logs oracle-2 --until 2026-11-25T15:41:59.78-03:00 -n 2
",
        "\
15:42:06 I rspamd.service  scanned message, score 0.6/15, action no action
15:42:12 I dovecot.service  imap-login: Login: user=<me>, method=PLAIN, TLS
15:42:20 D coeusd.service  poll: generation 26.05.20261124 is current  (x2 until 15:42:49)
15:43:00 E sshd.service  maximum authentication attempts exceeded for invalid user admin from 203.0.113.10 port 48855 ssh2 [preauth]
",
    ];
    assert_eq!(parts, expected);
    // a reader that has seen enough ends it
    let parts = follows("logs oracle-2 -n 1 -f --json", 2).await;
    let lines: Vec<Vec<Value>> = parts
        .iter()
        .map(|part| {
            let lines = part.lines();
            lines
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        })
        .collect();
    assert_eq!(lines.iter().map(Vec::len).collect::<Vec<_>>(), [1, 5]);
    assert_eq!(lines[1][4]["unit"], "sshd.service");
}
