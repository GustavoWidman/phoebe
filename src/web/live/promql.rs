//! every series phoebe reads from Prometheus, by what it means. this is the
//! one place PromQL is written: the rest of the source names a [Named] series and
//! the labels to narrow it to

use super::registry::{HeartbeatEntry, Registry, timer_of};

/// a series and the PromQL behind it. every tick asks for all of
/// [Named::TICK] at once; [Named::HISTORY] is asked in the background, to
/// tell since when a state holds; the trends, charts and alerts ask for the
/// others
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Named {
    /// 1 while a machine's node exporter answers its scrape, 0 while not
    Up,
    /// the last minute a machine answered
    LastUp,
    /// the last minute a machine did not answer
    LastDown,
    BootTime,
    /// `node_uname_info`, whose `exported_machine` is the architecture
    Uname,
    Cores,
    MemBytes,
    /// the size of the root filesystem
    DiskBytes,
    /// the fraction of cpu time spent working
    Cpu,
    /// the fraction of memory in use
    Mem,
    /// the fraction of swap in use, unset without swap
    Swap,
    /// the fraction of the root filesystem in use
    Disk,
    Load,
    /// bytes per second received on the machine's own interfaces
    Rx,
    /// bytes per second sent on the machine's own interfaces
    Tx,
    /// bytes per second read from the machine's own disks
    Read,
    /// bytes per second written to the machine's own disks
    Write,
    /// degrees Celsius of the hottest sensor, unset without one
    Temp,
    /// the size of each filesystem on a disk, by mountpoint, device and
    /// fstype; several may share one disk's space
    VolumeBytes,
    /// the fraction in use of each of [Named::VolumeBytes]
    VolumeUsed,
    /// how many units, or launchd jobs, are active
    UnitsActive,
    /// each unit, or launchd job, that failed, by machine and name
    UnitsFailed,
    /// when each failed unit's UnitFailed alert became active
    FailedSince,
    /// 1 while a node's prometheus, loki, alertmanager or blackbox exporter
    /// answers, by machine and job
    Stores,
    /// each registry service's unit as 1 in its current state and 0 in the
    /// others, by machine, name and state
    UnitState,
    /// the last minute each [Named::UnitState] was 0
    UnitLeft,
    /// 1 while the timer of a registry service's unit will start it again and
    /// 0 while it is stopped, by machine and the timer's name; unset for a
    /// unit without one
    TimerActive,
    /// the unix time each of [Named::TimerActive] last started its unit, 0 if
    /// it never did
    TimerRan,
    /// 1 while a probe succeeds from the node in `prober`
    ProbeOk,
    ProbeSeconds,
    /// the last minute a probe succeeded
    ProbeLastOk,
    /// the last minute a probe failed
    ProbeLastFailed,
    /// the first minute a probe ran
    ProbeFirst,
    /// the earliest certificate expiry a probe was served, as any node sees
    /// it, by service, machine and target
    CertExpiry,
    /// the unix time each registry service with a heartbeat last knew itself
    /// healthy, from the gauge on its machine, by service and machine
    Heartbeat,
    /// milliseconds the slowest of a service's probes took from each
    /// prober, the median over the window; unset where one of them failed
    /// for half of it
    Latency,
    /// set where one of a service's probes failed from each prober, for a
    /// minute or for half of a shorter window
    Failing,
    /// the fraction of the window's scrapes a machine answered
    UpShare,
    /// the fraction of the window's probe runs, over every node, that
    /// succeeded, by service and machine
    ProbeShare,
    /// the fraction of the window each registry service's unit was active, or
    /// had not failed while its timer was if it has one, by machine and name
    UnitShare,
    /// the fraction of the window each registry service's heartbeat was on
    /// time, by service and machine; unset while its machine does not answer
    BeatShare,
    /// the median across probers of [Named::Latency], by service and machine
    ServiceLatency,
    /// a sample of every alert at each evaluation of the window that fired
    /// it, by its labels
    Fired,
    /// every alert pending or firing, by its labels and `alertstate`
    Alerts,
}

impl Named {
    /// what every tick asks, each answered from the last few samples alone
    pub const TICK: [Self; 29] = [
        Self::Up,
        Self::BootTime,
        Self::Uname,
        Self::Cores,
        Self::MemBytes,
        Self::DiskBytes,
        Self::Cpu,
        Self::Mem,
        Self::Swap,
        Self::Disk,
        Self::Load,
        Self::Rx,
        Self::Tx,
        Self::Read,
        Self::Write,
        Self::Temp,
        Self::VolumeBytes,
        Self::VolumeUsed,
        Self::UnitsActive,
        Self::UnitsFailed,
        Self::FailedSince,
        Self::Stores,
        Self::UnitState,
        Self::TimerActive,
        Self::TimerRan,
        Self::ProbeOk,
        Self::ProbeSeconds,
        Self::CertExpiry,
        Self::Heartbeat,
    ];

    /// what the last few samples do not tell, each a walk over all that
    /// prometheus keeps: since when a state holds, and the hardware of a
    /// machine that is off. asked over [Named::EVER]
    pub const HISTORY: [Self; 10] = [
        Self::LastUp,
        Self::LastDown,
        Self::ProbeLastFailed,
        Self::ProbeLastOk,
        Self::ProbeFirst,
        Self::UnitLeft,
        Self::Uname,
        Self::Cores,
        Self::MemBytes,
        Self::DiskBytes,
    ];

    /// the window, in seconds, that stands for all that prometheus keeps
    pub const EVER: u64 = 90 * 24 * 3_600;

    /// its name, which recorded answers are kept under
    pub fn name(self) -> String {
        format!("{self:?}").to_lowercase()
    }

    /// the PromQL of the series, narrowed to the label matchers in `on`
    /// (`machine="lab"`, or nothing). over a window of more than a minute, in
    /// seconds, a gauge is its average; a rate is over a minute at least
    pub fn promql(self, registry: &Registry, on: &str, window: u64) -> String {
        let window = window.max(60);
        // a selector of `metric` with the matchers in `on` and those in `extra`
        let sel = |metric: &str, extra: &str| {
            let matchers: Vec<&str> = [on, extra].into_iter().filter(|m| !m.is_empty()).collect();
            format!("{metric}{{{}}}", matchers.join(", "))
        };
        let gauge = |metric: &str, extra: &str| match window {
            60 => sel(metric, extra),
            _ => format!("avg_over_time({}[{window}s])", sel(metric, extra)),
        };
        let bytes = |metric: &str, devices: &str| {
            format!(
                "sum by (machine) (rate({}[{window}s]))",
                sel(metric, devices)
            )
        };
        // the last minute that `condition` held: to the minute within a
        // week, to a quarter of an hour in the rest of what is kept
        let last = |condition: String| {
            format!(
                "max_over_time(timestamp({condition})[7d:1m]) or max_over_time(timestamp({condition})[{KEPT}:15m])"
            )
        };
        // a machine's hardware, as last scraped however long ago
        let latest = |selector: String| match window {
            60 => selector,
            _ => format!("last_over_time({selector}[{KEPT}:1h])"),
        };
        let units = names(registry.units().map(|(_, unit)| unit.to_owned()));
        let timers = names(registry.units().filter_map(|(_, unit)| timer_of(unit)));
        let probe = "service, machine, prober";

        match self {
            Self::Up => sel("up", r#"job="node""#),
            Self::LastUp => last(format!("{} == 1", sel("up", r#"job="node""#))),
            Self::LastDown => last(format!("{} == 0", sel("up", r#"job="node""#))),
            Self::BootTime => sel("node_boot_time_seconds", ""),
            Self::Uname => latest(sel("node_uname_info", "")),
            Self::Cores => format!(
                "count by (machine) ({})",
                latest(sel("node_cpu_seconds_total", r#"mode="idle""#))
            ),
            Self::MemBytes => format!(
                "{} or {}",
                latest(sel("node_memory_MemTotal_bytes", "")),
                latest(sel("node_memory_total_bytes", ""))
            ),
            Self::DiskBytes => latest(sel("node_filesystem_size_bytes", r#"mountpoint="/""#)),
            // idle, iowait and steal are not work; dividing by all of it,
            // rather than counting cores, holds up on virtual machines whose
            // idle counter runs faster than the clock. asking for what is
            // not work reads the fewest samples
            Self::Cpu => format!(
                "1 - sum by (machine) (rate({}[{window}s])) / sum by (machine) (rate({}[{window}s]))",
                sel("node_cpu_seconds_total", r#"mode=~"idle|iowait|steal""#),
                sel("node_cpu_seconds_total", "")
            ),
            // what darwin's Activity Monitor calls memory used: app memory,
            // wired and compressed
            Self::Mem => format!(
                "(1 - {} / {}) or (({} - {} + {} + {}) / {})",
                gauge("node_memory_MemAvailable_bytes", ""),
                gauge("node_memory_MemTotal_bytes", ""),
                gauge("node_memory_internal_bytes", ""),
                gauge("node_memory_purgeable_bytes", ""),
                gauge("node_memory_wired_bytes", ""),
                gauge("node_memory_compressed_bytes", ""),
                gauge("node_memory_total_bytes", "")
            ),
            // darwin's swap files come and go with what they hold, and a mac
            // that needs none has a total of 0
            Self::Swap => format!(
                "(1 - {} / ({} > 0)) or ({} / ({} > 0))",
                gauge("node_memory_SwapFree_bytes", ""),
                gauge("node_memory_SwapTotal_bytes", ""),
                gauge("node_memory_swap_used_bytes", ""),
                gauge("node_memory_swap_total_bytes", "")
            ),
            // on darwin, / is the system volume, whose container's free
            // space is the data volume's too
            Self::Disk => format!(
                "1 - {} / {}",
                gauge("node_filesystem_avail_bytes", r#"mountpoint="/""#),
                gauge("node_filesystem_size_bytes", r#"mountpoint="/""#)
            ),
            Self::Load => gauge("node_load1", ""),
            Self::Rx => bytes("node_network_receive_bytes_total", OWN_INTERFACES),
            Self::Tx => bytes("node_network_transmit_bytes_total", OWN_INTERFACES),
            Self::Read => bytes("node_disk_read_bytes_total", OWN_DISKS),
            Self::Write => bytes("node_disk_written_bytes_total", OWN_DISKS),
            // a sensor that is not there reads 0 or less, or something no
            // machine survives
            Self::Temp => format!(
                "max by (machine) (({} or {}) > 0 < 125)",
                gauge("node_hwmon_temp_celsius", ""),
                gauge("node_thermal_temperature_celsius", SENSORS)
            ),
            Self::VolumeBytes => format!(
                "{} {NOT_AN_IMAGE}",
                sel("node_filesystem_size_bytes", VOLUMES)
            ),
            Self::VolumeUsed => format!(
                "(1 - {} / {}) {NOT_AN_IMAGE}",
                sel("node_filesystem_avail_bytes", VOLUMES),
                sel("node_filesystem_size_bytes", VOLUMES)
            ),
            Self::UnitsActive => format!(
                "count by (machine) ({} == 1) or count by (machine) ({} == 0)",
                sel("node_systemd_unit_state", r#"state="active""#),
                sel("phoebe_launchd_job_failed", "")
            ),
            Self::UnitsFailed => format!(
                "{} == 1 or {} == 1",
                sel("node_systemd_unit_state", r#"state="failed""#),
                sel("phoebe_launchd_job_failed", "")
            ),
            Self::FailedSince => sel("ALERTS_FOR_STATE", r#"alertname="UnitFailed""#),
            Self::Stores => sel("up", r#"job=~"prometheus|loki|alertmanager|blackbox""#),
            Self::UnitState => unit_state(&sel, &units),
            Self::UnitLeft => last(format!("({}) == 0", unit_state(&sel, &units))),
            Self::TimerActive => sel(
                "node_systemd_unit_state",
                &format!(r#"{timers}, state="active""#),
            ),
            Self::TimerRan => sel("node_systemd_timer_last_trigger_seconds", &timers),
            Self::ProbeOk => sel("probe_success", ""),
            Self::ProbeSeconds => sel("probe_duration_seconds", ""),
            Self::ProbeLastOk => last(format!("{} == 1", sel("probe_success", ""))),
            Self::ProbeLastFailed => last(format!("{} == 0", sel("probe_success", ""))),
            Self::ProbeFirst => {
                let ran = format!("timestamp({})", sel("probe_success", ""));
                format!("min_over_time({ran}[{KEPT}:15m]) or min_over_time({ran}[7d:1m])")
            }
            Self::CertExpiry => format!(
                "min by (service, machine, target) ({})",
                sel("probe_ssl_earliest_cert_expiry", "")
            ),
            Self::Heartbeat => heartbeats(registry, |machine, heartbeat| {
                format!("max by (machine) ({})", sel(&heartbeat.metric, machine))
            }),
            // a gauge that went missing from a machine that answers is late.
            // before the service had one, nothing was measured
            Self::BeatShare => heartbeats(registry, |machine, heartbeat| {
                let gauge = sel(&heartbeat.metric, machine);
                let up = sel("up", &format!(r#"job="node", {machine}"#));
                let every = (window / 30).max(60);
                format!(
                    "avg_over_time((time() - max by (machine) ({gauge}) <= bool {} or 0 * (max by (machine) (last_over_time({gauge}[1d])) and max by (machine) ({up} == 1)))[{window}s:{every}s])",
                    heartbeat.within
                )
            }),
            Self::Latency => format!(
                "max by ({probe}) ({}) * 1000 unless min by ({probe}) ({}) < 0.5",
                typical_seconds(&sel, window),
                gauge("probe_success", "")
            ),
            // probes run every 15 seconds, so three of them in a row are not
            // a minute and four are
            Self::Failing => format!(
                "min by ({probe}) ({}) < {:.6}",
                gauge("probe_success", ""),
                1.0 - (50.0 / window as f64).min(0.5)
            ),
            Self::UpShare => format!("avg_over_time({}[{window}s])", sel("up", r#"job="node""#)),
            Self::ProbeShare => format!(
                "sum by (service, machine) (sum_over_time({0}[{window}s])) / sum by (service, machine) (count_over_time({0}[{window}s]))",
                sel("probe_success", "")
            ),
            // a job on a timer is active for a moment at a time, too short
            // for a scrape to see. one series each, by machine and name: a
            // unit whose type changed has two in the window it did
            Self::UnitShare => {
                let share = |state: &str, names: &str| {
                    let unit = sel(
                        "node_systemd_unit_state",
                        &format!(r#"{names}, state="{state}""#),
                    );
                    format!("avg by (machine, name) (avg_over_time({unit}[{window}s]))")
                };
                format!(
                    r#"(1 - {}) * label_replace({}, "name", "$1.service", "name", "(.+)[.]timer") or {} or 1 - avg by (machine, name) (avg_over_time({}[{window}s]))"#,
                    share("failed", &units),
                    share("active", &timers),
                    share("active", &units),
                    sel("phoebe_launchd_job_failed", &units)
                )
            }
            Self::ServiceLatency => format!(
                "quantile by (service, machine) (0.5, {})",
                Self::Latency.promql(registry, on, window)
            ),
            Self::Fired => format!("{}[{window}s]", sel("ALERTS", r#"alertstate="firing""#)),
            Self::Alerts => sel("ALERTS", ""),
        }
    }
}

/// the interfaces whose traffic is the machine's own: not loopback, and not
/// the tunnels, bridges and container links whose bytes also cross a
/// physical interface
const OWN_INTERFACES: &str = r#"device!~"lo[0-9]*|veth.*|docker.*|br-.*|virbr.*|podman.*|cni.*|tailscale.*|utun.*|awdl.*|llw.*|bridge.*|gif.*|stf.*|anpi.*|ap[0-9]+""#;

/// the disks whose traffic is the machine's own: not the mappings and arrays
/// whose bytes also cross a disk below them, and on darwin not the images,
/// whose bytes also cross the internal disk, disk0
const OWN_DISKS: &str = r#"device!~"dm-.*|md.*|loop.*|ram.*|zram.*|nbd.*|sr.*|disk[1-9][0-9]*""#;

/// every sensor but those apple silicon calibrates the others by, which
/// always read the same
const SENSORS: &str = r#"sensor!~".*tcal.*""#;

/// filesystems on a disk that hold what stays: not what a machine boots,
/// recovers or updates from, and not what darwin mounts for itself
const VOLUMES: &str = r#"fstype=~"ext[234]|xfs|btrfs|zfs|bcachefs|f2fs|jfs|apfs|hfs|ntfs3?|fuseblk|exfat|vfat", mountpoint!~"/(boot|efi)(/.*)?|/nix/store|/private/var/.*|/System/Volumes/.*|/Volumes/(Recovery|msu-target.*|tmp-mount.*)""#;

/// leaves out the read-only filesystems of darwin, which are disk images,
/// but for the system volume
const NOT_AN_IMAGE: &str = r#"unless on (machine, device, mountpoint) node_filesystem_readonly{fstype=~"apfs|hfs", mountpoint!="/"} == 1"#;

/// all that prometheus keeps, [Named::EVER] as PromQL writes it
const KEPT: &str = "90d";

/// how long a probe typically took over the window. the median, so that a few
/// that ran into their timeout do not show
fn typical_seconds(sel: &impl Fn(&str, &str) -> String, window: u64) -> String {
    let seconds = sel("probe_duration_seconds", "");
    match window {
        60 => seconds,
        _ => format!("quantile_over_time(0.5, {seconds}[{window}s])"),
    }
}

/// `name=~"<every unit of these>"`
fn names(units: impl Iterator<Item = String>) -> String {
    let names: Vec<String> = units.map(|unit| escape_regex(&unit)).collect();
    format!("name=~{}", quote(&names.join("|")))
}

/// systemd's unit states as they are, and a launchd job's as `failed` or
/// `active`, so both read the same way
fn unit_state(sel: &impl Fn(&str, &str) -> String, units: &str) -> String {
    let launchd = sel("phoebe_launchd_job_failed", units);
    format!(
        r#"{} or label_replace({launchd}, "state", "failed", "", "") or label_replace(1 - {launchd}, "state", "active", "", "")"#,
        sel("node_systemd_unit_state", units)
    )
}

/// what `of` asks of each heartbeat, given its machine's matcher, labelled
/// with its service
fn heartbeats(registry: &Registry, of: impl Fn(&str, &HeartbeatEntry) -> String) -> String {
    let each: Vec<String> = registry
        .heartbeats()
        .map(|(id, heartbeat)| {
            format!(
                r#"label_replace({}, "service", {}, "", "")"#,
                of(&matcher("machine", &id.machine.0), heartbeat),
                quote(&id.name.0)
            )
        })
        .collect();
    if each.is_empty() {
        // no service has a heartbeat: a query that answers nothing
        return "vector(0) > 0".to_owned();
    }
    each.join(" or ")
}

/// a PromQL or LogQL string literal: both take Go's escapes, which JSON's are
pub fn quote(text: &str) -> String {
    serde_json::to_string(text).expect("a string always serializes")
}

/// `text` as a regular expression that matches it alone
pub fn escape_regex(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if r"\.+*?()|[]{}^$".contains(c) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// `label="value"`, quoted
pub fn matcher(label: &str, value: &str) -> String {
    format!("{label}={}", quote(value))
}
