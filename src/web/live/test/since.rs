//! since when a state holds, and what stands in for an answer that did not
//! come, tick by tick over the recorded fleet

use super::Recorded;
use crate::web::{
    live::{
        prometheus::{self, Sample},
        promql::Named,
        snapshot::{self, Answers, Memory, Tick},
    },
    wire::*,
};

const TICK: i64 = 15_000;

/// the recorded fleet, one tick after another
struct Ticks {
    recorded: Recorded,
    now: i64,
    answers: Answers,
    history: Answers,
    memory: Memory,
}

impl Ticks {
    fn new() -> Self {
        let recorded = Recorded::load();
        Self {
            now: recorded.now,
            answers: Answers::default(),
            history: Answers::default(),
            memory: Memory::default(),
            recorded,
        }
    }

    /// `ms` later, prometheus answers as recorded but for `other`
    fn after(&mut self, ms: i64, other: Vec<(Named, Vec<Sample>)>) -> Snapshot {
        self.now += ms;
        for series in Named::TICK {
            self.answer(series);
        }
        for (series, samples) in other {
            self.answers.insert(series, self.now, samples);
        }
        self.build()
    }

    /// `ms` later, prometheus answers nothing
    fn silent(&mut self, ms: i64) -> Snapshot {
        self.now += ms;
        self.build()
    }

    fn answer(&mut self, series: Named) {
        if let Some(samples) = recorded(series) {
            self.answers.insert(series, self.now, samples);
        }
    }

    /// prometheus tells the history, as recorded
    fn told(&mut self) {
        for series in Named::HISTORY {
            self.history
                .insert(series, self.now, recorded(series).unwrap());
        }
    }

    fn build(&mut self) -> Snapshot {
        self.answers.expire(self.now);
        let tick = Tick {
            registry: &self.recorded.registry,
            node: &self.recorded.registry.machine,
            now: self.now,
            answers: &self.answers,
            history: &self.history,
        };
        snapshot::build(&tick, &mut self.memory, Vec::new())
    }
}

/// `None` for a series with no recording
fn recorded(series: Named) -> Option<Vec<Sample>> {
    let path = format!("{}/prometheus/{}.json", super::RECORDED, series.name());
    let body = std::fs::read_to_string(path).ok()?;
    Some(prometheus::vector(&body).unwrap())
}

/// the recorded samples of `series`, `machine`'s at `value`
fn but(series: Named, machine: &str, value: f64) -> (Named, Vec<Sample>) {
    let mut samples = recorded(series).unwrap();
    for sample in &mut samples {
        if sample.labels["machine"] == machine {
            sample.value = value;
        }
    }
    (series, samples)
}

fn machine<'a>(snapshot: &'a Snapshot, name: &str) -> &'a Machine {
    let mut machines = snapshot.machines.iter();
    machines.find(|machine| machine.name.0 == name).unwrap()
}

/// whether a machine is up, and since when it is or is not
fn presence(snapshot: &Snapshot, name: &str) -> (bool, Option<i64>) {
    match &machine(snapshot, name).state {
        MachineState::Up { since, .. } => (true, since.map(|since| since.0)),
        MachineState::Down { since } | MachineState::Resting { since } => {
            (false, since.map(|since| since.0))
        }
    }
}

/// every since of units and probes, in order
fn sinces(snapshot: &Snapshot) -> Vec<Option<Ms>> {
    let units = snapshot.services.iter().filter_map(|s| s.unit.as_ref());
    let probes = snapshot.services.iter().flat_map(|s| &s.probes);
    let views = probes.flat_map(|probe| &probe.views);
    units
        .map(|unit| unit.since)
        .chain(views.map(|view| view.since))
        .collect()
}

#[test]
fn a_since_is_absent_until_the_history_is_known_and_then_stays() {
    let mut ticks = Ticks::new();
    let first = ticks.after(0, vec![]);
    assert_eq!(presence(&first, "lab"), (true, None));
    assert!(sinces(&first).iter().all(Option::is_none));
    assert!(ticks.memory.unsure());

    ticks.told();
    let second = ticks.after(TICK, vec![]);
    let (up, since) = presence(&second, "lab");
    assert!(up && since.is_some_and(|since| since < ticks.now));
    assert!(sinces(&second).iter().all(Option::is_some));
    assert!(!ticks.memory.unsure());

    // whatever a later history says, or fails to
    ticks.history = Answers::default();
    for series in Named::HISTORY {
        ticks.history.insert(series, ticks.now, Vec::new());
    }
    let third = ticks.after(TICK, vec![]);
    assert_eq!(third.machines, second.machines);
    assert_eq!(third.services, second.services);
}

#[test]
fn a_change_the_ticks_see_begins_when_they_see_it() {
    let mut ticks = Ticks::new();
    ticks.told();
    ticks.after(0, vec![]);
    let down = ticks.after(TICK, vec![but(Named::Up, "lab", 0.0)]);
    let went = ticks.now;
    assert_eq!(presence(&down, "lab"), (false, Some(went)));
    assert!(!down.pulse.machines.contains_key("lab"));

    // and does not move while it holds
    let still = ticks.after(TICK, vec![but(Named::Up, "lab", 0.0)]);
    assert_eq!(presence(&still, "lab"), (false, Some(went)));

    let back = ticks.after(TICK, vec![]);
    assert_eq!(presence(&back, "lab"), (true, Some(ticks.now)));
}

#[test]
fn a_change_the_ticks_missed_is_for_the_history_to_tell() {
    let mut ticks = Ticks::new();
    ticks.told();
    let known = ticks.after(0, vec![]);
    // an hour nobody watched
    let after = ticks.after(3_600_000, vec![]);
    assert_eq!(presence(&after, "lab"), presence(&known, "lab"));
    assert!(ticks.memory.unsure());

    // lab was away for a while in it
    ticks.told();
    let left = ticks.now - 600_000;
    let mut last_down = recorded(Named::LastDown).unwrap();
    last_down.retain(|sample| sample.labels["machine"] != "lab");
    let labels = [("machine".to_owned(), "lab".to_owned())].into();
    last_down.push(Sample {
        labels,
        value: (left / 1_000) as f64,
    });
    ticks.history.insert(Named::LastDown, ticks.now, last_down);
    let told = ticks.after(TICK, vec![]);
    assert_eq!(
        presence(&told, "lab"),
        (true, Some(left / 1_000 * 1_000 + 60_000))
    );
    assert_eq!(presence(&told, "oracle-1"), presence(&known, "oracle-1"));
}

#[test]
fn a_unit_comes_back_with_the_since_it_had() {
    let mut ticks = Ticks::new();
    ticks.told();
    let before = ticks.after(0, vec![]);
    let unit = |snapshot: &Snapshot| {
        let mut services = snapshot.services.iter();
        let taproot = services.find(|service| service.name.0 == "taproot");
        taproot.unwrap().unit.clone().unwrap()
    };
    assert_eq!(unit(&before).state, UnitState::Active);

    // its machine does not answer for a moment
    let away = ticks.after(TICK, vec![but(Named::Up, "lab", 0.0)]);
    assert_eq!(unit(&away).state, UnitState::Unknown);
    assert_eq!(unit(&away).since, None);
    let back = ticks.after(TICK, vec![]);
    assert_eq!(unit(&back), unit(&before));

    // it comes back from a boot, so the unit cannot be older than that
    ticks.after(TICK, vec![but(Named::Up, "lab", 0.0)]);
    let boot = ticks.now / 1_000;
    let booted = ticks.after(TICK, vec![but(Named::BootTime, "lab", boot as f64)]);
    assert_eq!(unit(&booted).since, Some(Ms(boot * 1_000)));
}

#[test]
fn a_machine_that_is_off_keeps_its_hardware() {
    let mut ticks = Ticks::new();
    let mut cores = recorded(Named::Cores).unwrap();
    cores.retain(|sample| sample.labels["machine"] != "lab");
    let off = || vec![(Named::Cores, cores.clone())];
    let first = ticks.after(0, off());
    assert_eq!(machine(&first, "lab").hardware, None);
    ticks.told();
    let told = ticks.after(TICK, off());
    let known = machine(&told, "lab").hardware.clone();
    assert!(known.is_some());
    ticks.history = Answers::default();
    let later = ticks.after(TICK, off());
    assert_eq!(machine(&later, "lab").hardware, known);
}

#[test]
fn a_boot_time_that_drifts_is_the_same_boot() {
    let mut ticks = Ticks::new();
    ticks.told();
    let before = ticks.after(0, vec![]);
    let boot = |snapshot: &Snapshot| match machine(snapshot, "lab").state {
        MachineState::Up { booted_at, .. } => booted_at.unwrap(),
        _ => panic!("lab is up"),
    };
    let drifted = boot(&before).0 / 1_000 + 2;
    let after = ticks.after(TICK, vec![but(Named::BootTime, "lab", drifted as f64)]);
    assert_eq!(after.machines, before.machines);
}

#[test]
fn the_last_answers_stand_in_for_a_minute_and_then_nothing_does() {
    let mut ticks = Ticks::new();
    ticks.told();
    let measured = ticks.after(0, vec![]);
    for _ in 0..4 {
        let snapshot = ticks.silent(TICK);
        assert_eq!(snapshot, measured, "the pulse stands still too");
    }

    let silent = ticks.silent(TICK);
    let vitals = &silent.pulse.machines["lab"];
    assert_eq!(*vitals, Vitals::default(), "absent, not zero");
    assert!(silent.pulse.latency.is_empty());
    // a machine stays as it was last seen, its since with it
    assert_eq!(presence(&silent, "lab"), presence(&measured, "lab"));
    let MachineState::Up { units, volumes, .. } = &machine(&silent, "lab").state else {
        panic!("lab is up");
    };
    assert!(units.is_none() && volumes.is_empty());
    for service in &silent.services {
        assert!(service.probes.iter().all(|probe| probe.views.is_empty()));
        if let Some(unit) = &service.unit {
            assert_eq!(unit.state, UnitState::Unknown);
        }
    }

    // and all of it is back with the next answer
    let back = ticks.after(TICK, vec![]);
    assert_eq!(back.machines, measured.machines);
    assert_eq!(back.services, measured.services);
}

#[test]
fn a_machine_is_up_even_when_its_cpu_is_not_known() {
    let mut ticks = Ticks::new();
    let mut cpu = recorded(Named::Cpu).unwrap();
    cpu.retain(|sample| sample.labels["machine"] != "lab");
    let snapshot = ticks.after(0, vec![(Named::Cpu, cpu)]);
    let vitals = &snapshot.pulse.machines["lab"];
    assert_eq!(vitals.cpu, None);
    assert!(vitals.mem.is_some());
}

#[test]
fn a_unit_that_fails_between_ticks_fails_since_then() {
    let mut ticks = Ticks::new();
    ticks.after(0, vec![]);
    let mut failed = recorded(Named::UnitsFailed).unwrap();
    let labels = [("machine", "lab"), ("name", "backup.service")];
    failed.push(Sample {
        labels: labels.map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
        value: 1.0,
    });
    let snapshot = ticks.after(TICK, vec![(Named::UnitsFailed, failed)]);
    let MachineState::Up {
        units: Some(units), ..
    } = &machine(&snapshot, "lab").state
    else {
        panic!("lab is up");
    };
    assert_eq!(
        units.failed,
        [FailedUnit {
            name: "backup.service".into(),
            since: Some(Ms(ticks.now)),
        }]
    );
}

/// `(machine, device, fstype, mountpoint)` and a value
fn filesystem(of: (&str, &str, &str, &str), value: f64) -> Sample {
    let (machine, device, fstype, mountpoint) = of;
    let labels = [
        ("machine", machine),
        ("device", device),
        ("fstype", fstype),
        ("mountpoint", mountpoint),
    ];
    Sample {
        labels: labels.map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
        value,
    }
}

#[test]
fn volumes_that_share_a_disks_space_are_one() {
    let mounts = [
        (("altar", "/dev/disk3s7", "apfs", "/nix"), 0.5),
        (("altar", "/dev/disk3s1s1", "apfs", "/"), 0.5),
        (("altar", "/dev/disk12s1", "apfs", "/Volumes/films"), 0.25),
        (("lab", "/dev/sda3", "ext4", "/var/lib/pictures"), 0.3),
        (("lab", "/dev/sda3", "ext4", "/"), 0.3),
        (("lab", "tank/home", "zfs", "/tank/home"), 0.7),
        (("lab", "tank", "zfs", "/tank"), 0.7),
    ];
    let bytes = mounts.map(|(of, _)| filesystem(of, 1e12)).to_vec();
    let used = |more: f64| {
        mounts
            .map(|(of, used)| filesystem(of, used + more))
            .to_vec()
    };
    let volumes = |snapshot: &Snapshot, name: &str| -> Vec<(String, f64)> {
        let MachineState::Up { volumes, .. } = &machine(snapshot, name).state else {
            panic!("{name} is up");
        };
        let volumes = volumes.iter();
        volumes.map(|v| (v.mount.clone(), v.used)).collect()
    };
    let mut ticks = Ticks::new();
    let mut after = |more: f64| {
        let answers = vec![
            (Named::VolumeBytes, bytes.clone()),
            (Named::VolumeUsed, used(more)),
        ];
        ticks.after(TICK, answers)
    };

    let first = after(0.000_49);
    assert_eq!(
        volumes(&first, "altar"),
        [("/".to_owned(), 0.5), ("/Volumes/films".to_owned(), 0.25)]
    );
    assert_eq!(
        volumes(&first, "lab"),
        [("/".to_owned(), 0.3), ("/tank".to_owned(), 0.7)]
    );
    // between two thousandths it stays at the one it showed
    assert_eq!(after(0.000_51).machines, first.machines);
    assert_eq!(
        volumes(&after(0.001_2), "altar")[0],
        ("/".to_owned(), 0.501)
    );
}
