use super::{command, fleet, json, refuses, says, zone};
use crate::cli::{Answer as _, Command, alerts};

#[tokio::test]
async fn what_fires_comes_before_what_resolved() {
    let expected = "\
2 firing, 1 resolved from 2026-11-24 15:42:00 to 2026-11-25 15:42:00 (-03:00), seen from lab
from                 until        for  severity  rule            id                           summary
14:59:30             firing    42m30s  page      UnitFailed      0dc6658a43bd5ed1-1795629570  lavalink failed on oracle-1
2026-11-20 15:10:00  firing        5d  info      CertExpiring    c65de8af70af8920-1795198200  the certificate of https://derp.r3dlust.com, for derp on oracle-2, expires in 8d 23h 18m 0s
11:07:00             13:20:26   2h13m  page      DiskAlmostFull  25d13c49499f456f-1795615620  / on oracle-2 is 9.64% free
";
    assert_eq!(says("alerts").await.unwrap(), expected);
}

#[tokio::test]
async fn the_list_goes_back_as_far_as_it_is_told() {
    let listed = async |line: &str| -> (usize, String) {
        let answer = says(line).await.unwrap();
        let rows = answer.lines().filter(|line| line.contains("  page  "));
        (rows.count(), answer.lines().next().unwrap().to_owned())
    };
    assert_eq!(
        listed("alerts --since 15:30").await,
        (
            1,
            "2 firing, 0 resolved from 2026-11-25 15:30:00 to 15:42:00 (-03:00), seen from lab"
                .into()
        )
    );
    assert_eq!(
        listed("alerts --since 90d").await,
        (3, "2 firing, 2 resolved from 2026-10-25 15:42:00 to 2026-11-25 15:42:00 (-03:00), seen from lab".into())
    );
    let answer = says("alerts --since 90d").await.unwrap();
    assert!(
        answer.contains("\nit looked no further: no older alerts are kept\n"),
        "{answer}"
    );
}

#[tokio::test]
async fn a_node_that_was_not_heard_is_told_of() {
    let Command::Alerts(ask) = command("alerts --since 15:30") else {
        unreachable!();
    };
    let answer = alerts::ask(&fleet(0.0), &ask, &zone()).await.unwrap();
    let alerts::Answer::List(mut list) = answer else {
        panic!("{answer:?}");
    };
    list.silent.push("oracle-2".into());
    let text = alerts::Answer::List(list).text(&zone());
    assert_eq!(
        text.lines().nth(1),
        Some("prometheus does not answer on oracle-2, so what it alone fired may be missing")
    );
}

#[tokio::test]
async fn one_alert_is_told_with_how_it_went_and_where_to_read_on() {
    let answer = json("alerts").await;
    let id = answer["alerts"][0]["id"].as_str().unwrap();
    let expected = "\
UnitFailed (page): lavalink failed on oracle-1
firing since 14:59:30, for 42m30s; it is 2026-11-25 15:42:00 (-03:00), seen from lab
fired by altar, lab, oracle-1, oracle-2
labels alertname=UnitFailed instance=100.84.113.80:9100 job=node machine=oracle-1 name=lavalink.service service=lavalink severity=page state=failed
14:58:30  pending on oracle-1
14:58:34  pending on lab
14:58:37  pending on oracle-2
14:58:41  pending on altar
14:59:30  firing on oracle-1
14:59:34  firing on lab
14:59:37  firing on oracle-2
14:59:41  firing on altar
15:00:00  oracle-2 pushed it
what was written then: phoebe logs oracle-1/lavalink.service --around 2026-11-25T14:58:30-03:00
";
    assert_eq!(says(&format!("alerts {id}")).await.unwrap(), expected);
    assert_eq!(
        refuses("alerts 0123456789abcdef").await,
        "no alert 0123456789abcdef; `phoebe alerts --since 31d` lists them"
    );
}
