use serde_json::json;

use super::{json, refuses, says};

#[tokio::test]
async fn the_units_with_the_most_errors_come_first() {
    let expected = "\
the fleet: 42 units wrote in the 24 h before 2026-11-25 15:42:00 (-03:00), seen from lab
errors  lines  unit                                      service
  1200   1200  oracle-2/sshd.service
    30    428  oracle-1/lavalink.service                 lavalink
    21     21  lab/prometheus-blackbox-exporter.service
     8     12  oracle-1/systemd
     0   2540  altar//var/log/agents.log
37 more; -n 42 lists them all
";
    assert_eq!(says("units -n 5").await.unwrap(), expected);
}

#[tokio::test]
async fn a_machine_asked_about_is_not_told_again() {
    let expected = "\
laptop-mac: 4 units wrote in the 24 h before 2026-11-25 15:42:00 (-03:00), seen from lab
errors  lines  unit                     service
     0    777  /var/log/coeusd.log
     0    754  /var/log/nix-daemon.log
     0    752  /var/log/tailscaled.log
     0      1  /var/log/system.log
";
    assert_eq!(says("units laptop-mac").await.unwrap(), expected);
}

#[tokio::test]
async fn a_name_is_a_service_a_unit_or_the_file_of_a_job() {
    let units = async |what: &str| -> Vec<String> {
        let answer = json(&format!("units {what}")).await;
        let units = answer["units"].as_array().unwrap().iter();
        units
            .map(|unit| format!("{}/{}", unit["machine"], unit["unit"]).replace('"', ""))
            .collect()
    };
    let derp = [
        "oracle-2/tailscale-derper.service",
        "oracle-1/tailscale-derper.service",
    ];
    assert_eq!(units("derp").await, derp);
    assert_eq!(units("tailscale-derper").await, derp);
    assert_eq!(units("oracle-1/derp").await, derp[1..]);
    assert_eq!(units("oracle-1/systemd").await, ["oracle-1/systemd"]);
    assert_eq!(units("altar/coeusd").await, ["altar//var/log/coeusd.log"]);
    assert_eq!(
        units("altar//var/log/agents.log").await,
        ["altar//var/log/agents.log"]
    );
    let named = units("/var/log/coeusd.log").await;
    assert_eq!(
        named,
        [
            "altar//var/log/coeusd.log",
            "laptop-mac//var/log/coeusd.log"
        ]
    );
}

#[tokio::test]
async fn a_service_that_wrote_nothing_is_still_there() {
    let expected = "\
norn: no units wrote in the 24 h before 2026-11-25 15:42:00 (-03:00), seen from lab
";
    assert_eq!(says("units norn").await.unwrap(), expected);
}

#[tokio::test]
async fn a_name_nobody_has_is_refused_with_those_close_to_it() {
    assert_eq!(
        refuses("units lavalnk").await,
        r#"no unit "lavalnk" wrote in the last 24 h; close to it: lavalink, lavalink.service"#
    );
    assert_eq!(
        refuses("units orcale-1").await,
        r#"no unit "orcale-1" wrote in the last 24 h; close to it: oracle-1"#
    );
    assert_eq!(
        refuses("units lab/taprot.service").await,
        r#"no unit "taprot.service" wrote in the last 24 h on lab; close to it: taproot, taproot.service"#
    );
    assert_eq!(
        refuses("units lab/lavalink").await,
        r#"no unit "lavalink" wrote in the last 24 h on lab; it is on oracle-1"#
    );
    assert_eq!(
        refuses("units lab/sshd").await,
        r#"no unit "sshd" wrote in the last 24 h on lab; it is on oracle-2"#
    );
    assert_eq!(
        refuses("units labb/lavalink").await,
        r#"no machine "labb"; the machines are altar, desktop-nixos, lab, laptop-mac, oracle-1, oracle-2"#
    );
    assert_eq!(
        refuses("units portfolio").await,
        "oracle-2/portfolio is known by its probes alone, so which unit writes its logs is not known; `phoebe units oracle-2` lists those that write there"
    );
}

#[tokio::test]
async fn the_json_holds_what_the_text_leaves_out() {
    let answer = json("units oracle-1/lavalink -n 0").await;
    let expected = json!({
        "at": 1_795_632_120_000_i64,
        "node": "lab",
        "what": "oracle-1/lavalink",
        "machine": "oracle-1",
        "units": [],
        "left_out": 1,
    });
    assert_eq!(answer, expected);
}
