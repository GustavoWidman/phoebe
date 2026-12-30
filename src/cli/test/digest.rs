use super::{command, fleet, json, refuses, says, zone};
use crate::cli::{Answer as _, Command, digest};

/// `phoebe <line>` where no more than `most` lines of a stretch are read
async fn reads(line: &str, most: usize) -> digest::Answer {
    let Command::Digest(ask) = command(line) else {
        panic!("{line}");
    };
    digest::within(&fleet(0.0), &ask, &zone(), most)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_stretch_is_summed_up_worst_and_newest_first() {
    let expected = "\
oracle-1 from 2026-11-25 14:30:00 to 15:10:00 (-03:00): 169 lines, seen from lab
144 records, 13 E 10 W 96 I 25 D, in 21 patterns
count  before     source             first     last      pattern
    5     new  E  lavalink.service   14:57:03  14:58:25  java.lang.OutOfMemoryError: Java heap space
    5     new  E  systemd            14:57:03  14:58:25  lavalink.service: Main process exited, code=exited, status=1/FAILURE
    1     new  E  systemd            14:58:30  14:58:30  lavalink.service: Start request repeated too quickly.
    1     new  E  systemd            14:58:30  14:58:30  lavalink.service: Failed with result 'exit-code'.
    1     new  E  systemd            14:58:30  14:58:30  Failed to start Lavalink audio node.
    5     new  W  rocky-bot.service  14:59:10  15:09:10  lavalink node 'main' unreachable: connection refused 127.0.0.1:2333
    4     new  W  systemd            14:57:08  14:58:09  lavalink.service: Scheduled restart job, restart counter is at <*>.
    1     new  W  lavalink.service   14:56:12  14:56:12  Java heap 1.96 GiB of 2.00 GiB in use, GC overhead 41%
13 patterns more, of 121 records; -n 21 shows them all
";
    let line = "digest oracle-1 --since 14:30 --until 15:10 -n 8";
    assert_eq!(says(line).await.unwrap(), expected);
}

#[tokio::test]
async fn one_unit_is_not_told_on_every_row() {
    let expected = "\
oracle-1/lavalink from 2026-11-25 14:50:00 to 15:10:00 (-03:00): 35 lines, seen from lab
10 records, 5 E 1 W 4 I 0 D, in 3 patterns
count  before     first     last      pattern
    5     new  E  14:57:03  14:58:25  java.lang.OutOfMemoryError: Java heap space
    1     new  W  14:56:12  14:56:12  Java heap 1.96 GiB of 2.00 GiB in use, GC overhead 41%
    4       2  I  14:50:34  14:53:28  player update: <*> players, 0 frames lost
";
    let line = "digest oracle-1/lavalink --since 14:50 --until 15:10";
    assert_eq!(says(line).await.unwrap(), expected);
}

#[tokio::test]
async fn an_end_given_alone_has_an_hour_before_it() {
    let answer = json("digest lab --until 03:00").await;
    let hour = answer["to"].as_i64().unwrap() - answer["from"].as_i64().unwrap();
    assert_eq!(hour, 3_600_000);
}

/// a pattern is new when the stretch before was read and did not have it, never
/// when it was not
#[tokio::test]
async fn nothing_is_new_next_to_what_was_not_read() {
    let line = "digest oracle-2/sshd --since 6h";
    let whole = reads(line, 50_000).await;
    assert!(
        whole
            .patterns
            .iter()
            .all(|pattern| pattern.before.is_some())
    );

    let answer = reads(line, 10).await;
    assert_eq!(answer.lines, 10);
    assert!(answer.from > whole.from);
    assert!(
        answer
            .patterns
            .iter()
            .all(|pattern| pattern.before.is_none())
    );
    let expected = "\
oracle-2/sshd from 2026-11-25 14:56:27 to 15:42:00 (-03:00): 10 lines, seen from lab
10 records, 10 E 0 W 0 I 0 D, in 1 pattern
it looked no further: 10 lines were read
the rest: phoebe digest oracle-2/sshd --since 2026-11-25T09:42:00-03:00 --until 2026-11-25T14:56:27.001-03:00
nothing is known to be new: this was not read whole
count     first     last      pattern
   10  E  14:56:27  14:56:35  maximum authentication attempts exceeded for invalid user admin from 203.0.113.43 port <*> ssh2 [preauth]
";
    assert_eq!(answer.text(&zone()), expected);
    command(answer.rest.unwrap().strip_prefix("phoebe ").unwrap());

    // all of this week, whose week before is not kept
    let answer = reads("digest oracle-2/systemd --since 7d", 50_000).await;
    let expected = "\
oracle-2/systemd from 2026-11-18 15:42:00 to 2026-11-25 15:42:00 (-03:00): 1 line, seen from lab
1 record, 0 E 0 W 1 I 0 D, in 1 pattern
nothing is known to be new: what was before it was not read whole: no older logs are kept
count     first     last      pattern
    1  I  13:20:00  13:20:00  Starting Nix Garbage Collector...
";
    assert_eq!(answer.text(&zone()), expected);
}

#[tokio::test]
async fn no_lines_have_no_patterns() {
    let expected = "\
oracle-1/lavalink from 2026-11-25 15:22:00 to 15:42:00 (-03:00): no lines, seen from lab
in the last 24 h it wrote 428 lines
";
    assert_eq!(says("digest lavalink --since 20m").await.unwrap(), expected);
    assert_eq!(
        refuses("digest lab/zebra").await,
        r#"no unit "zebra" wrote in the last 24 h on lab"#
    );
}
