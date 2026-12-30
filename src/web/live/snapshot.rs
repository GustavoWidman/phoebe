//! the fleet at one moment, built from what this node's stores answered and
//! from what the ticks before saw. everything here is a function of those, so
//! recorded answers build the same snapshot as live ones

use std::collections::BTreeMap;

use super::{
    prometheus::Sample,
    promql::Named,
    registry::{MachineEntry, ProbeEntry, Registry, ServiceEntry, timer_of},
    since::{Held, Told},
};
use crate::web::{
    grid::{Unit, median},
    wire::*,
};

/// a minute, the step a state's history is known at
const MINUTE: i64 = 60_000;
/// how long an answer stands in for one that did not come
pub const KEEP: i64 = 60_000;
/// how much less or more of a volume is in use before it shows, which is as
/// fine as it is rounded
const VOLUME_STEP: f64 = 0.001;

/// what prometheus last answered to each query
#[derive(Clone, Debug, Default)]
pub struct Answers {
    series: BTreeMap<Named, Answer>,
}

#[derive(Clone, Debug)]
struct Answer {
    at: i64,
    samples: Vec<Sample>,
}

impl Answers {
    pub fn insert(&mut self, series: Named, at: i64, samples: Vec<Sample>) {
        self.series.insert(series, Answer { at, samples });
    }

    /// drops what is too old at `now` to stand in for an answer that did not
    /// come
    pub fn expire(&mut self, now: i64) {
        self.series.retain(|_, answer| now - answer.at <= KEEP);
    }

    /// when the latest answer was asked for
    fn at(&self) -> Option<i64> {
        self.series.values().map(|answer| answer.at).max()
    }

    /// the samples of `series` whose labels hold every `(name, value)`
    fn all<'a>(
        &'a self,
        series: Named,
        labels: &'a [(&'a str, &'a str)],
    ) -> impl Iterator<Item = &'a Sample> + 'a {
        self.series
            .get(&series)
            .into_iter()
            .flat_map(|answer| &answer.samples)
            .filter(move |sample| {
                labels.iter().all(|(name, value)| {
                    sample.labels.get(*name).map(String::as_str) == Some(value)
                })
            })
    }

    fn value(&self, series: Named, labels: &[(&str, &str)]) -> Option<f64> {
        self.all(series, labels).next().map(|sample| sample.value)
    }

    /// a time the series holds in epoch seconds, in epoch ms
    fn time(&self, series: Named, labels: &[(&str, &str)]) -> Option<i64> {
        self.value(series, labels)
            .map(|seconds| (seconds * 1_000.0) as i64)
    }

    /// when a state began that `other` tells the last minute not to hold,
    /// or when `first` has it if it always held; unset until both answered
    fn told(
        &self,
        other: Named,
        labels: &[(&str, &str)],
        first: impl FnOnce(&Self) -> Option<i64>,
    ) -> Option<Told> {
        Some(Told {
            asked: self.series.get(&other)?.at,
            began: self
                .time(other, labels)
                .map(|left| left + MINUTE)
                .or_else(|| first(self)),
        })
    }
}

/// what the ticks before this one saw: since when each state holds, and the
/// numbers that only show once they moved enough
#[derive(Clone, Debug, Default)]
pub struct Memory {
    /// whether each machine answers
    machines: BTreeMap<Hostname, Held<bool>>,
    booted: BTreeMap<Hostname, i64>,
    hardware: BTreeMap<Hostname, Hardware>,
    /// that a unit failed, by machine and unit
    failed: BTreeMap<(Hostname, String), Held<bool>>,
    /// when each machine's failed units were last read
    failures_read: BTreeMap<Hostname, i64>,
    /// the systemd state of each service's unit
    units: BTreeMap<ServiceId, Held<Option<String>>>,
    /// whether each probe succeeds, by service, target and node
    probes: BTreeMap<(ServiceId, String, Hostname), Held<bool>>,
    /// the fraction in use, by machine and mount
    volumes: BTreeMap<(Hostname, String), f64>,
}

impl Memory {
    /// whether [Named::HISTORY] can tell something the ticks did not see
    pub fn unsure(&self) -> bool {
        self.machines.values().any(Held::unsure)
            || self.units.values().any(Held::unsure)
            || self.probes.values().any(Held::unsure)
    }
}

pub struct Tick<'a> {
    pub registry: &'a Registry,
    /// the node whose stores answered
    pub node: &'a Hostname,
    pub now: i64,
    /// the answers to [Named::TICK]
    pub answers: &'a Answers,
    /// the answers to [Named::HISTORY], as last asked
    pub history: &'a Answers,
}

/// the fleet as `tick` shows it, with `alerts` as they are, and `memory`
/// brought up to it
pub fn build(tick: &Tick, memory: &mut Memory, alerts: Vec<Alert>) -> Snapshot {
    let Tick {
        registry,
        node: from,
        now,
        answers,
        ..
    } = *tick;
    let machines: Vec<Machine> = registry
        .machines
        .iter()
        .map(|(name, entry)| tick.machine(memory, name, entry))
        .collect();
    let services = registry
        .services
        .iter()
        .map(|(id, entry)| tick.service(memory, id, entry))
        .collect();
    let nodes = registry
        .nodes
        .iter()
        .map(|node| {
            let up = |job: &str| {
                answers.value(Named::Stores, &[("machine", &node.0), ("job", job)]) == Some(1.0)
            };
            Node {
                name: node.clone(),
                // the snapshot's own answers are its node's prometheus
                // answering
                prometheus: up("prometheus") || (node == from && answers.at().is_some()),
                loki: up("loki"),
                alertmanager: up("alertmanager"),
                blackbox: up("blackbox"),
            }
        })
        .collect();
    Snapshot {
        schema: SCHEMA,
        served_by: from.clone(),
        nodes,
        pulse: Pulse {
            at: Ms(answers.at().unwrap_or(now)),
            machines: machines
                .iter()
                .filter(|machine| matches!(machine.state, MachineState::Up { .. }))
                .map(|machine| (machine.name.0.clone(), tick.vitals(&machine.name)))
                .collect(),
            latency: registry
                .services
                .iter()
                .filter_map(|(id, entry)| Some((id.path(), tick.latency(id, entry)?)))
                .collect(),
        },
        machines,
        services,
        alerts,
    }
}

impl Tick<'_> {
    fn machine(&self, memory: &mut Memory, name: &Hostname, entry: &MachineEntry) -> Machine {
        let on = [("machine", name.0.as_str())];
        // a virtual machine's boot time drifts by a second or so, which is
        // no boot
        let booted = match (
            self.answers.time(Named::BootTime, &on),
            memory.booted.get(name).copied(),
        ) {
            (Some(at), Some(held)) if (at - held).abs() <= MINUTE => Some(held),
            (Some(at), _) => {
                memory.booted.insert(name.clone(), at);
                Some(at)
            }
            (None, held) => held,
        };
        if let Some(up) = self.answers.value(Named::Up, &on) {
            let up = up == 1.0;
            let mut held = Held::next(memory.machines.remove(name), up, self.now, |up| {
                let (other, first) = match up {
                    true => (Named::LastDown, booted),
                    false => (Named::LastUp, None),
                };
                self.history.told(other, &on, |_| first)
            });
            if up {
                held = held.after(booted);
            }
            memory.machines.insert(name.clone(), held);
        }
        if let Some(scraped) = hardware(self.answers, &name.0) {
            memory.hardware.insert(name.clone(), scraped);
        } else if !memory.hardware.contains_key(name)
            && let Some(kept) = hardware(self.history, &name.0)
        {
            memory.hardware.insert(name.clone(), kept);
        }
        let held = memory.machines.get(name);
        let since = held.and_then(|held| held.since).map(Ms);
        let state = match held.is_some_and(|held| held.state) {
            true => MachineState::Up {
                since,
                booted_at: booted.map(Ms),
                units: self.units(memory, name),
                volumes: self.volumes(memory, name),
            },
            false if entry.always_on => MachineState::Down { since },
            false => MachineState::Resting { since },
        };
        Machine {
            name: name.clone(),
            os: entry.os,
            always_on: entry.always_on,
            hardware: memory.hardware.get(name).cloned(),
            state,
        }
    }

    /// a machine's units, if both how many run and which failed was measured
    fn units(&self, memory: &mut Memory, machine: &Hostname) -> Option<Units> {
        let on = [("machine", machine.0.as_str())];
        let active = self.answers.value(Named::UnitsActive, &on)? as u32;
        self.answers.series.get(&Named::UnitsFailed)?;
        let mut names: Vec<&String> = self
            .answers
            .all(Named::UnitsFailed, &on)
            .filter_map(|sample| sample.labels.get("name"))
            .collect();
        names.sort();
        names.dedup();
        let mut before = BTreeMap::new();
        for name in &names {
            let key = (machine.clone(), (*name).clone());
            before.extend(memory.failed.remove_entry(&key));
        }
        memory.failed.retain(|(on, _), _| on != machine);
        // a unit that was not among those read before had not failed then
        let read = memory.failures_read.insert(machine.clone(), self.now);
        let failed = names
            .into_iter()
            .map(|name| {
                let key = (machine.clone(), name.clone());
                let before = before
                    .remove(&key)
                    .or_else(|| read.map(|read| Held::seen(false, read)));
                let held = Held::next(before, true, self.now, |_| {
                    let began = self.answers.time(
                        Named::FailedSince,
                        &[("machine", &machine.0), ("name", name.as_str())],
                    )?;
                    Some(Told {
                        asked: self.now,
                        began: Some(began),
                    })
                });
                let since = held.since.map(Ms);
                memory.failed.insert(key, held);
                FailedUnit {
                    name: name.clone(),
                    since,
                }
            })
            .collect();
        Some(Units { active, failed })
    }

    /// a machine's volumes: of those that share one disk's space, `/` or the
    /// one with the shortest path
    fn volumes(&self, memory: &mut Memory, machine: &Hostname) -> Vec<Volume> {
        let on = [("machine", machine.0.as_str())];
        let mut mounts: Vec<(&str, String, f64)> = self
            .answers
            .all(Named::VolumeBytes, &on)
            .filter(|sample| sample.value > 0.0)
            .filter_map(|sample| {
                let label = |name: &str| sample.labels.get(name).map(String::as_str);
                let disk = disk(label("device")?, label("fstype")?);
                Some((label("mountpoint")?, disk, sample.value))
            })
            .collect();
        mounts.sort_by_key(|(mount, ..)| (mount.len(), *mount));
        let mut volumes: Vec<Volume> = Vec::new();
        let mut disks: Vec<String> = Vec::new();
        for (mount, disk, bytes) in mounts {
            let measured = self.answers.value(
                Named::VolumeUsed,
                &[("machine", &machine.0), ("mountpoint", mount)],
            );
            let Some(measured) = measured.filter(|_| !disks.contains(&disk)) else {
                continue;
            };
            disks.push(disk);
            let used = memory
                .volumes
                .entry((machine.clone(), mount.to_owned()))
                .or_insert(f64::INFINITY);
            // held until it moved a whole step, so one that sits between two
            // does not flip from one to the other
            if (measured - *used).abs() >= VOLUME_STEP {
                *used = (measured.clamp(0.0, 1.0) * 1_000.0).round() / 1_000.0;
            }
            volumes.push(Volume {
                mount: mount.to_owned(),
                bytes: bytes as u64,
                used: *used,
            });
        }
        volumes.sort_by(|a, b| a.mount.cmp(&b.mount));
        volumes
    }

    fn vitals(&self, machine: &Hostname) -> Vitals {
        let value = |series, unit: Unit| {
            self.answers
                .value(series, &[("machine", &machine.0)])
                .map(|value| unit.round(value))
        };
        Vitals {
            cpu: value(Named::Cpu, Unit::Fraction),
            mem: value(Named::Mem, Unit::Fraction),
            disk: value(Named::Disk, Unit::Fraction),
            swap: value(Named::Swap, Unit::Fraction),
            load1: value(Named::Load, Unit::Load),
            rx: value(Named::Rx, Unit::Bytes),
            tx: value(Named::Tx, Unit::Bytes),
            read: value(Named::Read, Unit::Bytes),
            write: value(Named::Write, Unit::Bytes),
            temp: value(Named::Temp, Unit::Celsius),
        }
    }

    fn service(&self, memory: &mut Memory, id: &ServiceId, entry: &ServiceEntry) -> Service {
        let up = memory
            .machines
            .get(&id.machine)
            .is_some_and(|held| held.state);
        Service {
            name: id.name.clone(),
            machine: id.machine.clone(),
            unit: entry
                .unit
                .as_ref()
                .map(|unit| self.unit(memory, id, unit, up)),
            probes: entry
                .probes
                .iter()
                .map(|probe| self.probe(memory, id, probe))
                .collect(),
            heartbeat: entry.heartbeat.as_ref().map(|heartbeat| {
                let within_ms = heartbeat.within as i64 * 1_000;
                let healthy_at = self.answers.time(
                    Named::Heartbeat,
                    &[("service", &id.name.0), ("machine", &id.machine.0)],
                );
                let state = match healthy_at {
                    _ if !up || !self.answers.series.contains_key(&Named::Heartbeat) => {
                        HeartbeatState::Unknown
                    }
                    None => HeartbeatState::Missing,
                    Some(at) if self.now - at > within_ms => HeartbeatState::Late,
                    Some(_) => HeartbeatState::Fresh,
                };
                Heartbeat {
                    metric: heartbeat.metric.clone(),
                    within_ms,
                    state,
                    healthy_at: healthy_at.map(Ms),
                }
            }),
        }
    }

    fn unit(&self, memory: &mut Memory, id: &ServiceId, name: &str, up: bool) -> UnitStatus {
        let measured = self
            .answers
            .value(Named::UnitsActive, &[("machine", &id.machine.0)])
            .is_some();
        if !up || !measured || !self.answers.series.contains_key(&Named::UnitState) {
            return UnitStatus {
                name: name.to_owned(),
                state: UnitState::Unknown,
                since: None,
                timer: None,
            };
        }
        let on = [("machine", id.machine.0.as_str()), ("name", name)];
        // systemd forgets a unit that is neither loaded nor wanted
        let current = self
            .answers
            .all(Named::UnitState, &on)
            .find(|sample| sample.value == 1.0)
            .and_then(|sample| sample.labels.get("state"))
            .cloned();
        let state = match current.as_deref() {
            Some("active") => UnitState::Active,
            Some("activating" | "reloading" | "refreshing") => UnitState::Activating,
            Some("failed") => UnitState::Failed,
            _ => UnitState::Inactive,
        };
        let timer = self.timer(id, name);
        // a run that ends between two scrapes is only seen by its timer
        let ran_at = timer
            .as_ref()
            .and_then(|timer| timer.ran_at)
            .filter(|_| state == UnitState::Inactive)
            .map(|at| at.0);
        let booted = memory.booted.get(&id.machine).copied();
        let held = Held::next(memory.units.remove(id), current, self.now, |state| {
            let state = state.as_deref().unwrap_or_default();
            let [machine, name] = on;
            self.history
                .told(Named::UnitLeft, &[machine, name, ("state", state)], |_| {
                    booted.filter(|_| !state.is_empty())
                })
        })
        .after(booted)
        .after(ran_at);
        let since = held.since.map(Ms);
        memory.units.insert(id.clone(), held);
        UnitStatus {
            name: name.to_owned(),
            state,
            since,
            timer,
        }
    }

    /// the timer that starts `unit`, if its machine has one loaded
    fn timer(&self, id: &ServiceId, unit: &str) -> Option<Timer> {
        let timer = timer_of(unit)?;
        let on = [("machine", id.machine.0.as_str()), ("name", timer.as_str())];
        Some(Timer {
            active: self.answers.value(Named::TimerActive, &on)? == 1.0,
            ran_at: self
                .answers
                .time(Named::TimerRan, &on)
                .filter(|at| *at > 0)
                .map(Ms),
        })
    }

    fn probe(&self, memory: &mut Memory, service: &ServiceId, probe: &ProbeEntry) -> Probe {
        let target = [
            ("service", service.name.0.as_str()),
            ("machine", service.machine.0.as_str()),
            ("target", probe.target.as_str()),
        ];
        let views = self
            .registry
            .nodes
            .iter()
            .filter_map(|node| {
                let [service_on, machine_on, target_on] = target;
                let on = [service_on, machine_on, target_on, ("prober", &node.0)];
                let ok = self.answers.value(Named::ProbeOk, &on)? == 1.0;
                let key = (service.clone(), probe.target.clone(), node.clone());
                let held = Held::next(memory.probes.remove(&key), ok, self.now, |ok| {
                    let other = match ok {
                        true => Named::ProbeLastFailed,
                        false => Named::ProbeLastOk,
                    };
                    self.history.series.get(&Named::ProbeFirst)?;
                    self.history
                        .told(other, &on, |history| history.time(Named::ProbeFirst, &on))
                });
                let since = held.since.map(Ms);
                memory.probes.insert(key, held);
                Some(ProbeView {
                    node: node.clone(),
                    ok,
                    since,
                })
            })
            .collect();
        Probe {
            kind: probe.kind,
            target: probe.target.clone(),
            tls: probe.tls(),
            cert_expires_at: self.answers.time(Named::CertExpiry, &target).map(Ms),
            views,
        }
    }

    /// the median, across the nodes that reach all of a service's probes, of
    /// the slowest of them, in milliseconds
    fn latency(&self, id: &ServiceId, entry: &ServiceEntry) -> Option<f64> {
        let slowest = |node: &Hostname| {
            entry.probes.iter().try_fold(0.0_f64, |slowest, probe| {
                let on = [
                    ("service", id.name.0.as_str()),
                    ("machine", id.machine.0.as_str()),
                    ("target", probe.target.as_str()),
                    ("prober", node.0.as_str()),
                ];
                let ok = self.answers.value(Named::ProbeOk, &on)? == 1.0;
                let seconds = self.answers.value(Named::ProbeSeconds, &on)?;
                ok.then_some(slowest.max(seconds * 1_000.0))
            })
        };
        if entry.probes.is_empty() {
            return None;
        }
        median(self.registry.nodes.iter().filter_map(slowest).collect())
            .map(|ms| Unit::Millis.round(ms))
    }
}

/// what a filesystem takes its space from: all the volumes of one apfs
/// container share its disk, and all the datasets of a zfs pool the pool
fn disk(device: &str, fstype: &str) -> String {
    let end = match fstype {
        "apfs" => device
            .strip_prefix("/dev/disk")
            .and_then(|rest| rest.find('s'))
            .map(|slice| "/dev/disk".len() + slice),
        "zfs" => device.find('/'),
        _ => None,
    };
    device[..end.unwrap_or(device.len())].to_owned()
}

fn hardware(answers: &Answers, name: &str) -> Option<Hardware> {
    let on = [("machine", name)];
    let arch = answers
        .all(Named::Uname, &on)
        .find_map(|sample| sample.labels.get("exported_machine"))?;
    Some(Hardware {
        arch: match arch.as_str() {
            "arm64" => "aarch64",
            "amd64" => "x86_64",
            other => other,
        }
        .to_owned(),
        cores: answers.value(Named::Cores, &on)? as u32,
        mem_bytes: answers.value(Named::MemBytes, &on)? as u64,
        disk_bytes: answers.value(Named::DiskBytes, &on)? as u64,
    })
}
