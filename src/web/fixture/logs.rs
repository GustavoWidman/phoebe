//! the simulated fleet's logs: what each machine writes while it is up, at
//! moments drawn from its seed, and the story's own lines. each line is kept
//! as its program writes it, and read as the real fleet's are

use std::{collections::BTreeMap, sync::OnceLock};

use regex::{Regex, RegexBuilder};

use super::{
    fleet::{MACHINES, MachineSpec, SERVICES},
    signal::{hash, mix},
    story::{
        CERT_RENEWED, CERT_RETRY, DESKTOP_UP, GC, LAB_PROBE_FAILS, LAB_PROBE_OK, LAPTOP_SLEEPS,
        LAPTOP_WAKES, LAVALINK_FAILED, LAVALINK_OOM, LAVALINK_RESTARTED, MINUTE, ROUTE_LOST,
        ROUTE_RESTORED, SECOND, brt, unit, up,
    },
};
use crate::web::{
    live::read::{Written, plain, read},
    query::{LineId, Pattern, Pick, Search},
    wire::{Hostname, Level, LogLine, LogSource, LogVolume, Ms, ServiceName, UnitState},
};

/// a line as it is stored. its id is where it sorts: by time, then in the
/// order written
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: LineId,
    machine: &'static str,
    /// the unit, or the log file on darwin
    pub unit: &'static str,
    /// the level the journal files it at; none in a file
    filed: Option<Level>,
    line: String,
}

/// the `k`th line `machine` writes at `at`, epoch ms
fn entry(
    at: i64,
    k: i64,
    machine: &'static str,
    unit: &'static str,
    level: Level,
    line: String,
) -> Entry {
    Entry {
        id: LineId {
            ns: at * 1_000_000 + k * 1_000,
            hash: mix(hash_of(machine) ^ hash_of(unit) ^ hash_of(&line), at + k),
        },
        machine,
        unit,
        filed: (!unit.starts_with('/')).then_some(level),
        line,
    }
}

fn hash_of(text: &str) -> u64 {
    text.bytes().fold(0, |seed: u64, byte| {
        seed.wrapping_mul(31).wrapping_add(u64::from(byte))
    })
}

impl Entry {
    fn at(&self) -> i64 {
        self.id.ns / 1_000_000
    }

    fn log_line(self, raw: bool) -> Option<LogLine> {
        let at = Ms(self.at());
        let reading = read(Written {
            line: &self.line,
            at,
            machine: self.machine,
            filed: self.filed,
        })?;
        let (text, fields) = match raw {
            true => (plain(&self.line).into_owned(), Vec::new()),
            false => (reading.text, reading.fields),
        };
        Some(LogLine {
            id: self.id.to_string(),
            at,
            machine: Hostname::from(self.machine),
            unit: self.unit.to_owned(),
            level: reading.level,
            text,
            fields,
            more: reading.more,
        })
    }
}

/// which lines a reader wants
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub machine: Pick,
    pub unit: Pick,
    /// lines that name one of these hosts
    pub hosts: Vec<&'static str>,
    /// each an expression a line has to match, or must not
    pub terms: Vec<(bool, Regex)>,
    pub level: Option<Level>,
    pub raw: bool,
}

/// whether `name`, a unit or a launchd label, is the one that writes as
/// `unit`
fn writes_as(name: &str, unit: &str) -> bool {
    name == unit
        || unit.rsplit_once('/').is_some_and(|(_, file)| {
            !name.starts_with('/') && file.starts_with(name.rsplit('.').next().unwrap_or(name))
        })
}

impl Filter {
    /// takes on the search, or says why it cannot be run
    pub fn search(&mut self, search: &Search) -> Result<(), String> {
        for term in &search.0 {
            let pattern = match &term.pattern {
                Pattern::Text(text) => regex::escape(text),
                Pattern::Regex(pattern) => pattern.clone(),
            };
            let regex = RegexBuilder::new(&pattern)
                .case_insensitive(true)
                .build()
                .map_err(|error| error.to_string())?;
            self.terms.push((term.wanted, regex));
        }
        Ok(())
    }

    fn admits(&self, machine: &str, unit: &str) -> bool {
        self.machine.admits(machine)
            && (self.unit.only.is_empty()
                || self.unit.only.iter().any(|name| writes_as(name, unit)))
            && !self.unit.not.iter().any(|name| writes_as(name, unit))
    }

    fn holds(&self, line: &str) -> bool {
        (self.hosts.is_empty() || self.hosts.iter().any(|host| line.contains(host)))
            && self
                .terms
                .iter()
                .all(|(wanted, regex)| regex.is_match(line) == *wanted)
    }
}

/// every line in `[from, to]`, epoch ms, that `filter` wants, oldest first
pub fn between(from: i64, to: i64, filter: &Filter) -> Vec<(LineId, LogLine)> {
    let mut entries: Vec<Entry> = MACHINES
        .iter()
        .filter(|machine| filter.machine.admits(machine.name))
        .flat_map(|machine| background(machine, from, to, filter))
        .chain(
            scripted()
                .iter()
                .filter(|entry| {
                    (from..=to).contains(&entry.at()) && filter.admits(entry.machine, entry.unit)
                })
                .cloned(),
        )
        .filter(|entry| filter.holds(&entry.line))
        .collect();
    entries.sort_by_key(|entry| (entry.id.ns, entry.id.hash));
    entries
        .into_iter()
        .filter_map(|entry| Some((entry.id, entry.log_line(filter.raw)?)))
        .filter(|(_, line)| filter.level.is_none_or(|least| line.level <= least))
        .collect()
}

/// how many of the lines `filter` wants there are in each of `buckets`
/// steps from `from`, up to `now`
pub fn volume(from: i64, step: i64, buckets: usize, now: i64, filter: &Filter) -> LogVolume {
    let mut volume = LogVolume {
        from: Ms(from),
        step_ms: step,
        error: vec![0; buckets],
        warn: vec![0; buckets],
        other: vec![0; buckets],
    };
    let to = (from + step * buckets as i64 - 1).min(now);
    for (_, line) in between(from, to, filter) {
        let bucket = ((line.at.0 - from) / step) as usize;
        match line.level {
            Level::Error => volume.error[bucket] += 1,
            Level::Warn => volume.warn[bucket] += 1,
            Level::Info | Level::Debug => volume.other[bucket] += 1,
        }
    }
    volume
}

/// every unit that wrote in the 24 hours up to `now`
pub fn sources(now: i64) -> Vec<LogSource> {
    let mut counts: BTreeMap<(Hostname, String), (u64, u64)> = BTreeMap::new();
    for (_, line) in between(now - 24 * 60 * MINUTE, now, &Filter::default()) {
        let (lines, errors) = counts.entry((line.machine, line.unit)).or_default();
        *lines += 1;
        *errors += u64::from(line.level == Level::Error);
    }
    let mut sources: Vec<LogSource> = counts
        .into_iter()
        .map(|((machine, unit), (lines, errors))| LogSource {
            service: SERVICES
                .iter()
                .find(|service| {
                    service.machine == machine.0
                        && service.unit.is_some_and(|own| writes_as(own, &unit))
                })
                .map(|service| ServiceName::from(service.name)),
            machine,
            unit,
            lines,
            errors,
        })
        .collect();
    sources.sort_by(|a, b| (&a.machine, b.lines, &a.unit).cmp(&(&b.machine, a.lines, &b.unit)));
    sources
}

/// lines come in slots of this length, each holding up to two
const SLOT: i64 = 15 * SECOND;

/// what `machine` writes in `[from, to]` that `filter` may want while nothing
/// in particular happens
fn background<'a>(
    machine: &'static MachineSpec,
    from: i64,
    to: i64,
    filter: &'a Filter,
) -> impl Iterator<Item = Entry> + 'a {
    let templates = templates(machine.name);
    let seed = hash_of(machine.name);
    (from.div_euclid(SLOT)..=to.div_euclid(SLOT))
        .flat_map(move |slot| {
            let count = match hash(seed, slot) {
                r if r < 0.35 => 0,
                r if r < 0.8 => 1,
                _ => 2,
            };
            (0..count).map(move |k| (slot, k))
        })
        .filter_map(move |(slot, k)| {
            let draw = mix(seed, slot * 4 + k + 1);
            let at = slot * SLOT + (draw % SLOT as u64) as i64;
            let (unit, level, template) = templates[(draw >> 20) as usize % templates.len()];
            let running = (from..=to).contains(&at)
                && filter.admits(machine.name, unit)
                && up(machine, at)
                && alive(machine, unit, at);
            running.then(|| entry(at, k, machine.name, unit, level, fill(template, draw, at)))
        })
        .chain(scan(machine, from, to, filter))
}

/// someone tries the mail server's door now and then: one message many times
/// in a row, its numbers different each time
fn scan(
    machine: &'static MachineSpec,
    from: i64,
    to: i64,
    filter: &Filter,
) -> impl Iterator<Item = Entry> {
    const EVERY: i64 = 47 * MINUTE;
    const TRIES: i64 = 40;
    let scanned = machine.name == "oracle-2" && filter.admits(machine.name, "sshd.service");
    let scans = scanned.then(|| (from - TRIES * SECOND).div_euclid(EVERY)..=to.div_euclid(EVERY));
    scans
        .into_iter()
        .flatten()
        .flat_map(|scan| (0..TRIES).map(move |k| (scan, k, scan * EVERY + k * 900)))
        .filter(move |(_, _, at)| (from..=to).contains(at))
        .map(move |(scan, k, at)| {
            let draw = mix(scan as u64, k);
            let line = format!(
                "error: maximum authentication attempts exceeded for invalid user admin from 203.0.113.{} port {} ssh2 [preauth]",
                mix(7, scan) % 250 + 1,
                30_000 + draw % 30_000,
            );
            entry(at, 0, machine.name, "sshd.service", Level::Info, line)
        })
}

/// whether the unit writing a line is running: a registry service's unit
/// writes nothing while it is not active
fn alive(machine: &MachineSpec, name: &str, at: i64) -> bool {
    SERVICES
        .iter()
        .find(|service| service.machine == machine.name && service.unit == Some(name))
        .is_none_or(|service| unit(service, 0, at).0 == UnitState::Active)
}

/// `{h}` becomes a short hash and `{n}` a digit, both drawn from `draw`, and
/// `{t}` the moment in RFC 3339, `{d}` with a space between date and time
fn fill(template: &str, draw: u64, at: i64) -> String {
    let digits = "0123456789abcdefghijklmnopqrstuvwxyz".as_bytes();
    let short: String = (0..6)
        .map(|i| digits[((draw >> (i * 6)) % 36) as usize] as char)
        .collect();
    let digit = ((draw >> 40) % 9 + 1).to_string();
    let mut line = template.replace("{h}", &short).replace("{n}", &digit);
    if line.contains("{t}") || line.contains("{d}") {
        let at = jiff::Timestamp::from_millisecond(at).expect("the story is within jiff's years");
        line = line
            .replace("{t}", &format!("{at:.3}"))
            .replace("{d}", &at.strftime("%Y-%m-%d %H:%M:%S").to_string());
    }
    line
}

type Template = (&'static str, Level, &'static str);

fn templates(machine: &str) -> &'static [Template] {
    use Level::{Debug, Info};
    match machine {
        "altar" => &[
            (
                "/var/log/agents.log",
                Info,
                "[{t} INFO  agents::session] session started in ~/GitHub/nix",
            ),
            ("/var/log/agents.log", Info, "tool call: cargo build, 4{n}s"),
            (
                "/var/log/coeusd.log",
                Debug,
                "{d}.104518 DEBUG poll: darwin generation is current",
            ),
            (
                "/var/log/nix-daemon.log",
                Info,
                "copied 1{n} paths from cache.r3dlust.com",
            ),
        ],
        "desktop-nixos" => &[
            (
                "coeusd.service",
                Debug,
                "poll: generation 26.05.20261124 is current",
            ),
            (
                "NetworkManager.service",
                Info,
                "<info> dhcp4 (enp5s0): lease renewed",
            ),
            (
                "tailscaled.service",
                Info,
                "magicsock: home DERP is now 'sao'",
            ),
        ],
        "lab" => &[
            (
                "ferrisync-bench.service",
                Info,
                "run 14/30 iter {n}: 1.{n}2 GiB/s, p99 {n}.1 ms",
            ),
            (
                "rustfs.service",
                Info,
                "PUT ferrisync/run-14/{h}.tar.zst 200",
            ),
            (
                "taproot.service",
                Info,
                "[{d}] [--------] [info ] [sync.go:88] sync ok, 0 changes",
            ),
            (
                "nix-daemon.service",
                Info,
                "building '/nix/store/{h}-ferrisync-0.9.2.drv'",
            ),
            (
                "netbird.service",
                Info,
                "peer altar connected, relayed=false",
            ),
            (
                "nfs-server.service",
                Info,
                "client 100.119.88.94 renewed its lease",
            ),
            (
                "coeusd.service",
                Debug,
                "poll: generation 26.05.20261125 is current",
            ),
        ],
        "laptop-mac" => &[
            (
                "/var/log/coeusd.log",
                Debug,
                "{d}.104518 DEBUG poll: darwin generation is current",
            ),
            (
                "/var/log/tailscaled.log",
                Info,
                "magicsock: endpoints changed: 2 endpoints",
            ),
            (
                "/var/log/nix-daemon.log",
                Info,
                "copied {n} paths from cache.r3dlust.com",
            ),
        ],
        "oracle-1" => &[
            (
                "upstreamer.service",
                Info,
                "GET /nix-cache-info 200 2ms host=cache.r3dlust.com",
            ),
            (
                "upstreamer.service",
                Info,
                "GET /{h}.narinfo 200 3ms host=cache.r3dlust.com",
            ),
            (
                "niks3.service",
                Info,
                "time={t} level=INFO msg=\"narinfo hit\" path={h}-ripgrep-14.1.1 duration={n}ms",
            ),
            (
                "niks3.service",
                Info,
                "time={t} level=INFO msg=\"upload finished\" paths=3 size=41.2MiB from=lab",
            ),
            (
                "heimdall.service",
                Info,
                r#"{"timestamp":"{t}","level":"INFO","message":"request finished","http":{"method":"GET","path":"/api/health","status":200},"took_ms":{n},"error":null}"#,
            ),
            (
                "lavalink.service",
                Info,
                "player update: {n} players, 0 frames lost",
            ),
            (
                "rocky-bot.service",
                Info,
                "{t}  INFO rocky::gateway: heartbeat acknowledged latency=4{n}ms shard=0",
            ),
            (
                "tailscale-derper.service",
                Info,
                "derp: {n} clients connected",
            ),
            (
                "tailscaled.service",
                Debug,
                "magicsock: endpoints changed: 3 endpoints",
            ),
            (
                "coeusd.service",
                Debug,
                "poll: generation 26.05.20261124 is current",
            ),
            ("podman-yt-cipher.service", Info, "decipher ok, 1{n}ms"),
            (
                "postgresql.service",
                Info,
                "[77] LOG:  checkpoint complete: wrote 2{n}4 buffers",
            ),
        ],
        _ => &[
            ("upstreamer.service", Info, "GET / 200 1ms host=r3dlust.com"),
            (
                "upstreamer.service",
                Info,
                "GET /blog/ 200 2ms host=r3dlust.com",
            ),
            (
                "postfix.service",
                Info,
                "connect from mail-ej1-f41.google.com[209.85.218.41]",
            ),
            (
                "rspamd.service",
                Info,
                "scanned message, score 0.{n}/15, action no action",
            ),
            (
                "dovecot.service",
                Info,
                "imap-login: Login: user=<me>, method=PLAIN, TLS",
            ),
            (
                "adguardhome.service",
                Info,
                "{d}.218340 [info] dns: 4{n}2 queries in the last minute, 1{n}% blocked",
            ),
            (
                "rspamd.service",
                Info,
                r#"{"ts":"{t}","level":"warn","msg":"slow symbol","symbol":"DKIM_CHECK","took_ms":1{n}4,"task":"{h}"}"#,
            ),
            ("copyparty.service", Info, "GET /pub/ 200 from 100.88.1.4"),
            (
                "tailscale-derper.service",
                Info,
                "derp: {n} clients connected",
            ),
            (
                "coeusd.service",
                Debug,
                "poll: generation 26.05.20261124 is current",
            ),
        ],
    }
}

/// the story's lines, oldest first
fn scripted() -> &'static [Entry] {
    static SCRIPTED: OnceLock<Vec<Entry>> = OnceLock::new();
    SCRIPTED.get_or_init(|| {
        use Level::{Error, Info, Warn};
        let oom = "java.lang.OutOfMemoryError: Java heap space";
        let exited = "lavalink.service: Main process exited, code=exited, status=1/FAILURE";
        let mut lines: Vec<(i64, &'static str, &'static str, Level, String)> = vec![
            (brt(13, 20, 0), "oracle-2", "systemd", Info, "Starting Nix Garbage Collector...".into()),
            (GC, "oracle-2", "nix-gc.service", Info, "deleting garbage... 1841 store paths deleted, 39.2 GiB freed".into()),
            (LAPTOP_SLEEPS - 2 * SECOND, "laptop-mac", "/var/log/system.log", Info, "kernel[0]: PMRD: Sleep reason: Clamshell Sleep".into()),
            (brt(14, 56, 12), "oracle-1", "lavalink.service", Warn, "Java heap 1.96 GiB of 2.00 GiB in use, GC overhead 41%".into()),
            
            (LAVALINK_OOM + 300, "oracle-1", "systemd", Error, exited.into()),
            (LAVALINK_FAILED, "oracle-1", "systemd", Error, "lavalink.service: Start request repeated too quickly.".into()),
            (LAVALINK_FAILED + 200, "oracle-1", "systemd", Error, "lavalink.service: Failed with result 'exit-code'.".into()),
            (LAVALINK_FAILED + 400, "oracle-1", "systemd", Error, "Failed to start Lavalink audio node.".into()),
            (LAVALINK_RESTARTED - SECOND, "oracle-1", "systemd", Info, "Starting Lavalink audio node...".into()),
            (LAVALINK_RESTARTED, "oracle-1", "systemd", Info, "Started Lavalink audio node.".into()),
            (LAVALINK_RESTARTED + 11 * SECOND, "oracle-1", "rocky-bot.service", Info, "lavalink node 'main' connected, resuming 2 players".into()),
            (CERT_RETRY, "oracle-2", "tailscale-derper.service", Warn, "acme: renewing derp.r3dlust.com failed: 429 rate limited, retrying in 44m".into()),
            (ROUTE_LOST, "lab", "netbird.service", Warn, "route 0.0.0.0/0 via peer oracle-2 lost, falling back to direct".into()),
            (ROUTE_RESTORED, "lab", "netbird.service", Info, "route 0.0.0.0/0 via peer oracle-2 restored".into()),
            (LAB_PROBE_OK, "lab", "prometheus-blackbox-exporter.service", Info, "probe https://r3dlust.com ok, 200 in 27ms".into()),
            (CERT_RENEWED - 2 * SECOND, "oracle-2", "tailscale-derper.service", Info, "acme: renewing derp.r3dlust.com".into()),
            (CERT_RENEWED, "oracle-2", "tailscale-derper.service", Info, "acme: certificate for derp.r3dlust.com obtained, valid until 2027-02-23".into()),
            (LAPTOP_WAKES + SECOND, "laptop-mac", "/var/log/system.log", Info, "kernel[0]: PMRD: Wake reason: EC.LidOpen".into()),
            (LAPTOP_WAKES + 4 * SECOND, "laptop-mac", "/var/log/tailscaled.log", Info, "magicsock: home DERP is now 'sao'".into()),
        ];
        let mut crashes = vec![LAVALINK_OOM];
        // restarted four times, out of memory 16 seconds into each
        for restart in 1..=4 {
            let at = brt(14, 57, 8) + (restart - 1) * 20_500;
            let counter = format!("lavalink.service: Scheduled restart job, restart counter is at {restart}.");
            lines.push((at, "oracle-1", "systemd", Warn, counter));
            crashes.push(at + 16 * SECOND);
            lines.push((at + 16 * SECOND + 300, "oracle-1", "systemd", Error, exited.into()));
        }
        lines.extend(crashes.into_iter().flat_map(|at| {
            [oom].into_iter().chain(TRACE).map(move |line| (at, "oracle-1", "lavalink.service", Error, line.to_owned()))
        }));
        lines.extend(every(brt(14, 59, 10), LAVALINK_RESTARTED, 150 * SECOND).map(|at| {
            let text = "lavalink node 'main' unreachable: connection refused 127.0.0.1:2333";
            (at, "oracle-1", "rocky-bot.service", Warn, text.into())
        }));
        lines.extend(every(LAB_PROBE_FAILS, LAB_PROBE_OK, MINUTE).map(|at| {
            let text = "probe https://r3dlust.com: context deadline exceeded after 10s";
            (at, "lab", "prometheus-blackbox-exporter.service", Error, text.into())
        }));
        for (from, to) in DESKTOP_UP {
            lines.push((from + 14 * SECOND, "desktop-nixos", "systemd", Info, "Startup finished in 3.1s (firmware) + 2.4s (loader) + 1.9s (kernel) + 6.8s (userspace) = 14.2s.".into()));
            lines.push((to - 3 * SECOND, "desktop-nixos", "systemd-logind.service", Info, "Power key pressed short.".into()));
        }

        lines.sort_by_key(|(at, ..)| *at);
        // lines of one moment keep their order
        let mut last = (0, 0);
        lines
            .into_iter()
            .map(|(at, machine, unit, level, line)| {
                last = (at, if at == last.0 { last.1 + 1 } else { 0 });
                entry(at, last.1, machine, unit, level, line)
            })
            .collect()
    })
}

/// where lavalink was each time it ran out of memory
const TRACE: [&str; 5] = [
    "\tat java.base/java.util.Arrays.copyOf(Arrays.java:3537)",
    "\tat lavalink.server.player.AudioLoader.load(AudioLoader.kt:61)",
    "Caused by: java.io.IOException: track buffer full",
    "\tat com.sedmelluq.discord.lavaplayer.tools.io.MessageInput.next(MessageInput.java:44)",
    "\t... 12 more",
];

/// `from`, then every `period` before `to`
fn every(from: i64, to: i64, period: i64) -> impl Iterator<Item = i64> {
    (0..)
        .map(move |k| from + k * period)
        .take_while(move |at| *at < to)
}
