use serde_json::json;

use super::{command, fleet, json, refuses, says, zone};
use crate::{
    cli::{Answer as _, Command, status, status::Told},
    web::wire::{Hostname, MachineState},
};

/// the fleet `t` seconds after its timeline starts
async fn status_at(t: f64) -> status::Answer {
    let Command::Status(ask) = command("status") else {
        unreachable!();
    };
    status::ask(&fleet(t), &ask).await.unwrap()
}

#[tokio::test]
async fn what_is_wrong_comes_first() {
    let expected = "\
2026-11-25 15:42:00 (-03:00), seen from lab
health  since                   for  problem                                                            alert
bad     14:59:30             42m30s  lavalink.service failed (oracle-1)                                 0dc6658a43bd5ed1-1795629570
warn    15:21:02             20m58s  lab cannot reach portfolio (oracle-2)
warn    2026-11-20 15:10:00      5d  The certificate of derp.r3dlust.com is about to expire (oracle-2)  c65de8af70af8920-1795198200
machine        state       for  cpu  mem  fullest volume    failed units
altar          up        11d2h  15%  68%  41% /             0
desktop-nixos  resting  16h32m
lab            up        6d19h  83%  62%  62% /mnt/archive  0
laptop-mac     resting   2h37m
oracle-1       up        23d4h  17%  61%  47% /             1
oracle-2       up        23d4h  11%  43%  71% /             0
services: 19 of 21 ok
1 alert resolved in the last 24 h
";
    assert_eq!(says("status").await.unwrap(), expected);
}

#[tokio::test]
async fn a_machine_is_told_with_all_it_runs() {
    let expected = "\
2026-11-25 15:42:00 (-03:00), seen from lab
oracle-2: Up since 2026-11-02 11:42:00 (23d4h)
nixos, aarch64, 4 cores, 24 GiB of memory
cpu 11%, load 0.61, mem 43%, swap 5%, in 254 kB/s, out 649 kB/s, read 145 kB/s, write 1.1 MB/s
volumes: / 71% of 186 GiB
units: 231 active, 0 failed
service          health                            since                   for
adguard          ok      Up                        2026-11-02 11:42:00   23d4h
copyparty        ok      Up                        2026-11-02 11:42:00   23d4h
derp             ok      Up                        2026-11-02 11:42:00   23d4h
logrotate        ok      Waiting for its next run  15:00:00                42m
mail             ok      Up                        2026-11-02 11:42:00   23d4h
mcsmanager       ok      Up                        2026-11-02 11:42:00   23d4h
norn             ok      Up
portfolio        warn    lab cannot reach it       15:21:02             20m58s
tailscale-proxy  ok      Up
alerts in the last 24 h
from                 until       for  severity  rule            id                           summary
2026-11-20 15:10:00  firing       5d  info      CertExpiring    c65de8af70af8920-1795198200  the certificate of https://derp.r3dlust.com, for derp on oracle-2, expires in 8d 23h 18m 0s
11:07:00             13:20:26  2h13m  page      DiskAlmostFull  25d13c49499f456f-1795615620  / on oracle-2 is 9.64% free
";
    assert_eq!(says("status oracle-2").await.unwrap(), expected);
    let expected = "\
2026-11-25 15:42:00 (-03:00), seen from lab
laptop-mac: Resting since 13:05:00 (2h37m)
darwin, aarch64, 12 cores, 36 GiB of memory, may be off
no alerts in the last 24 h
";
    assert_eq!(says("status laptop-mac").await.unwrap(), expected);
    let failed = "
units: 213 active, 1 failed
  lavalink.service failed since 14:58:30 (43m30s)
";
    let answer = says("status oracle-1").await.unwrap();
    assert!(answer.contains(failed), "{answer}");
}

#[tokio::test]
async fn a_service_is_told_on_each_machine_that_runs_it() {
    let expected = "\
2026-11-25 15:42:00 (-03:00), seen from lab
norn on oracle-1 is ok: Up
heartbeat norn_healthy_timestamp_seconds fresh, healthy at 15:40:00, late after 1h
no alerts in the last 24 h
what it writes: phoebe logs oracle-1/norn
norn on oracle-2 is ok: Up
heartbeat norn_healthy_timestamp_seconds fresh, healthy at 15:40:00, late after 1h
no alerts in the last 24 h
what it writes: phoebe logs oracle-2/norn
";
    assert_eq!(says("status norn").await.unwrap(), expected);
}

#[tokio::test]
async fn a_service_is_told_with_all_that_is_known_of_it() {
    let expected = "\
2026-11-25 15:42:00 (-03:00), seen from lab
lavalink on oracle-1 is bad: Its unit failed since 14:58:30 (43m30s)
unit lavalink.service failed since 14:58:30 (43m30s)
alerts in the last 24 h
from      until      for  severity  rule        id                           summary
14:59:30  firing  42m30s  page      UnitFailed  0dc6658a43bd5ed1-1795629570  lavalink failed on oracle-1
what it writes: phoebe logs oracle-1/lavalink
";
    assert_eq!(says("status lavalink").await.unwrap(), expected);
    // which unit writes its logs is not known, as it has only probes
    let expected = "\
2026-11-25 15:42:00 (-03:00), seen from lab
portfolio on oracle-2 is warn: lab cannot reach it since 15:21:02 (20m58s)
http https://r3dlust.com reached by altar, oracle-1, oracle-2; not reached by lab since 15:21:02 (20m58s); certificate until 2026-12-28 (32d13h)
http https://blog.r3dlust.com reached by altar, lab, oracle-1, oracle-2; certificate until 2027-01-21 (56d16h)
http https://guswid.com reached by altar, lab, oracle-1, oracle-2; certificate until 2027-02-22 (89d1h)
http https://blog.guswid.com reached by altar, lab, oracle-1, oracle-2; certificate until 2027-02-23 (89d22h)
latency 13 ms
no alerts in the last 24 h
";
    assert_eq!(says("status portfolio").await.unwrap(), expected);
    let expected = "\
2026-11-25 15:42:00 (-03:00), seen from lab
logrotate on oracle-2 is ok: Waiting for its next run since 15:00:00 (42m)
unit logrotate.service inactive since 15:00:00 (42m)
timer active, last ran at 15:00:00
no alerts in the last 24 h
what it writes: phoebe logs oracle-2/logrotate
";
    assert_eq!(says("status oracle-2/logrotate").await.unwrap(), expected);
}

#[tokio::test]
async fn what_is_neither_is_refused_with_what_reads_it() {
    assert_eq!(
        refuses("status sshd").await,
        r#"no machine or service "sshd"; if it is a unit, `phoebe logs sshd` reads what it writes"#
    );
    assert_eq!(
        refuses("status oracle-1/lavalnk --node lab").await,
        r#"no machine or service "lavalnk"; close to it: lavalink; if it is a unit, `phoebe logs --node lab oracle-1/lavalnk` reads what it writes"#
    );
    assert_eq!(
        refuses("status lab/lavalink").await,
        "lavalink is not a service of lab; it is on oracle-1"
    );
}

#[tokio::test]
async fn a_fleet_that_is_well_says_so_in_a_line() {
    let answer = status_at(1_080.0).await;
    let text = answer.text(&zone());
    assert_eq!(text.lines().nth(1), Some("nothing is wrong"), "{text}");
    assert!(text.contains("\nservices: 21 of 21 ok\n"), "{text}");
}

/// a store that does not answer is told of, but once: not beside the alert or
/// the machine that is down that says it
#[tokio::test]
async fn a_store_that_does_not_answer_keeps_the_fleet_from_being_well() {
    let mut snapshot = fleet(1_080.0).look(0).await.unwrap();
    assert_eq!(status::whole(&snapshot).silent, Vec::<String>::new());
    let lab = |name: &Hostname| name.0 == "lab";
    let node = snapshot.nodes.iter_mut().find(|node| lab(&node.name));
    node.unwrap().loki = false;
    let answer = status::Answer {
        told: Told::Fleet(status::whole(&snapshot)),
        ..status_at(1_080.0).await
    };
    let text = answer.text(&zone());
    let expected = "\
health  since  for  problem                      alert
warn                loki does not answer on lab
machine ";
    let (_, wrong) = text.split_once('\n').unwrap();
    assert!(wrong.starts_with(expected), "{text}");

    let mut told = snapshot.clone();
    let mut alert = fleet(0.0).look(0).await.unwrap().alerts.remove(0);
    alert.rule = "NodeUnhealthy".into();
    alert.machine = Some("lab".into());
    alert.labels.insert("job".into(), "loki".into());
    told.alerts.push(alert);
    let fleet = status::whole(&told);
    assert_eq!(fleet.problems.len(), 1);
    assert_eq!(fleet.problems[0].title, "loki does not answer on lab");
    assert_eq!(fleet.silent, Vec::<String>::new());

    let machine = snapshot.machines.iter_mut().find(|on| lab(&on.name));
    machine.unwrap().state = MachineState::Down { since: None };
    assert_eq!(status::whole(&snapshot).silent, Vec::<String>::new());
}

#[tokio::test]
async fn the_json_of_the_fleet_is_what_the_text_is_made_of() {
    let answer = json("status").await;
    assert_eq!(answer["problems"][1]["title"], "lab cannot reach portfolio");
    assert_eq!(answer["problems"][1]["where"], "oracle-2");
    assert_eq!(
        answer["services"],
        json!({"total": 21, "ok": 19, "unknown": 0})
    );
    let machine = &answer["machines"][2];
    assert_eq!(machine["fullest"]["mount"], "/mnt/archive");
    assert_eq!(machine["state"], "up");
    let answer = json("status oracle-1").await;
    assert_eq!(answer["services"]["lavalink"]["health"], "bad");
    let answer = json("status lavalink").await;
    assert_eq!(answer["services"][0]["service"]["unit"]["state"], "failed");
}
