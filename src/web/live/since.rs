//! since when a state holds. the ticks see a state change, and what
//! prometheus keeps tells of the time before the first tick and of any break
//! between two. once known, a since stays as it is while its state holds

/// a state and since when it holds, as the ticks saw it
#[derive(Clone, Debug, PartialEq)]
pub struct Held<S> {
    pub state: S,
    /// epoch ms; unset while it is not known
    pub since: Option<i64>,
    /// the last tick that saw it
    seen: i64,
    /// the tick from which on it was watched without a break, while what
    /// came before is still to be asked
    unsure: Option<i64>,
}

/// what prometheus tells of a state
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told {
    /// when it was asked
    pub asked: i64,
    /// when the state began, if that is within what it keeps
    pub began: Option<i64>,
}

/// two ticks further apart than this may have missed a change between them
const BREAK: i64 = 60_000;
/// how much later than the ticks saw it prometheus may say a state began
/// before it is another one that began: its history is by the minute
const SLACK: i64 = 2 * 60_000;

impl<S: PartialEq> Held<S> {
    /// `state` as seen at `at`, for a change after it to be seen
    pub fn seen(state: S, at: i64) -> Self {
        Self {
            state,
            since: None,
            seen: at,
            unsure: None,
        }
    }

    /// `state` as seen at `now`, after `before`; `told` answers what
    /// prometheus tells of a state, if it was asked
    pub fn next(
        before: Option<Self>,
        state: S,
        now: i64,
        told: impl FnOnce(&S) -> Option<Told>,
    ) -> Self {
        let mut held = match before {
            Some(before) => {
                let watched = now - before.seen <= BREAK;
                match before.state == state {
                    true => Self {
                        seen: now,
                        unsure: before.unsure.or((!watched).then_some(now)),
                        ..before
                    },
                    false => Self {
                        state,
                        since: watched.then_some(now),
                        seen: now,
                        unsure: (!watched).then_some(now),
                    },
                }
            }
            None => Self {
                state,
                since: None,
                seen: now,
                unsure: Some(now),
            },
        };
        if let Some(unsure) = held.unsure
            && let Some(told) = told(&held.state)
            && told.asked >= unsure
        {
            held.unsure = None;
            held.since = match (held.since, told.began.map(|began| began.min(now))) {
                (Some(since), Some(began)) if began > since + SLACK => Some(began),
                (Some(since), _) => Some(since),
                (None, began) => began,
            };
        }
        held
    }

    /// not since before `floor`, such as the boot of the machine it is on
    pub fn after(mut self, floor: Option<i64>) -> Self {
        self.since = self.since.map(|since| since.max(floor.unwrap_or(since)));
        self
    }

    /// whether only prometheus can tell since when it holds
    pub fn unsure(&self) -> bool {
        self.unsure.is_some()
    }
}
