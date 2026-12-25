//! the real fleet's answers, recorded from a node's stores by [record],
//! parsed into the wire types as the live source parses them

mod answers;
mod feed;
mod heartbeat;
mod hook;
mod logs;
mod read;
mod record;
mod registry;
mod since;
mod store;
mod trends;

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

use serde::Deserialize;

use super::{
    alertmanager,
    alerts::{self, Seen, Sources},
    prometheus,
    promql::Named,
    registry::Registry,
    snapshot::{self, Answers, Memory, Tick},
};
use crate::web::wire::{Alert, Hostname, Snapshot};

const RECORDED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/web/live/test/recorded");

/// what [record] wrote, read back
pub struct Recorded {
    pub registry: Registry,
    pub now: i64,
    pub history_step: i64,
}

impl Recorded {
    pub const DAY: i64 = 24 * 3_600_000;

    pub fn file(name: &str) -> String {
        std::fs::read_to_string(format!("{RECORDED}/{name}"))
            .unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    pub fn load() -> Self {
        #[derive(Deserialize)]
        struct Meta {
            now: i64,
            history_step: i64,
        }
        let meta: Meta = serde_json::from_str(&Self::file("meta.json")).unwrap();
        Self {
            registry: Registry::parse(Self::file("fleet.json").as_bytes()).unwrap(),
            now: meta.now,
            history_step: meta.history_step,
        }
    }

    /// what was answered to each of `series` at `self.now`; one with no
    /// recording is one prometheus did not answer
    fn answers_to(&self, series: &[Named]) -> Answers {
        let mut answers = Answers::default();
        for series in series {
            let name = format!("prometheus/{}.json", series.name());
            if Path::new(RECORDED).join(&name).exists() {
                let samples = prometheus::vector(&Self::file(&name)).unwrap();
                answers.insert(*series, self.now, samples);
            }
        }
        answers
    }

    pub fn answers(&self) -> Answers {
        self.answers_to(&Named::TICK)
    }

    pub fn history(&self) -> Answers {
        self.answers_to(&Named::HISTORY)
    }

    pub fn alerts(&self) -> Vec<Alert> {
        let firing =
            alertmanager::firing(&Self::file("alertmanager/alerts.json"), self.now).unwrap();
        let history = prometheus::matrix(&Self::file("prometheus/history.json")).unwrap();
        let episodes = alerts::episodes(&history, self.history_step);
        let seen: BTreeMap<Hostname, Seen> = self
            .registry
            .nodes
            .iter()
            .map(|node| {
                let rules =
                    prometheus::rule_alerts(&Self::file(&format!("nodes/{node}/alerts.json")))
                        .unwrap();
                let fired =
                    prometheus::vector(&Self::file(&format!("nodes/{node}/fired.json"))).unwrap();
                (node.clone(), Seen::new(&rules, &fired))
            })
            .collect();
        alerts::list(&Sources {
            now: self.now,
            range: Self::DAY,
            firing: Some(&firing),
            episodes: &episodes,
            step: self.history_step,
            seen: &seen,
            summaries: &HashMap::new(),
        })
    }

    /// the first tick's snapshot, with the history known
    pub fn snapshot(&self) -> Snapshot {
        self.tick(
            &self.registry,
            &self.answers(),
            self.now,
            &mut Memory::default(),
        )
    }

    /// what a tick at `now` publishes of `registry`
    pub fn tick(
        &self,
        registry: &Registry,
        answers: &Answers,
        now: i64,
        memory: &mut Memory,
    ) -> Snapshot {
        let tick = Tick {
            registry,
            now,
            answers,
            history: &self.history(),
        };
        snapshot::build(&tick, memory, self.alerts())
    }
}
