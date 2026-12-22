//! What the scheduler tells an operator about each tick (D18R R2c).
//!
//! The reconciler turns a host's failure into data so that one broken host
//! cannot stop the others. Data nobody reads is silence, so the scheduler reads
//! it here. Saying it *every* time would be its own failure: at a five-second
//! tick one broken host is 17,280 identical lines a day, which buries the one
//! line that is new. So this module speaks only about change:
//!
//! ```text
//! tick:      1     2     3     4     5     6  ...   720
//! host:     fail  fail  fail   ok    ok    ok
//! event:   Failing  -     -  Recovered - -        (summary, if anything to say)
//! ```
//!
//! and, once a window, repeats what is still wrong with a count.

use chief_of_staff_daemon_api::ControlPlaneError;
use chief_of_staff_service_reconciler::{FailureClass, ReconcileAction, ReconcileReport};
use chief_of_staff_service_registry::HostName;
use std::collections::{BTreeMap, BTreeSet};

/// Scheduled ticks between summaries: one hour at a five-second interval.
pub const SUMMARY_TICKS: u32 = 720;

/// Transition events one host may cause in a summary window.
///
/// A supervised host can influence whether its own inspection fails, so
/// "report every change" alone would let one that flaps flood the log.
pub const MAX_TRANSITIONS_PER_WINDOW: u32 = 6;

/// The most unreadable records named individually for one change.
const MAX_UNREADABLE_EVENTS: usize = 32;

/// Why storage is believed unhealthy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageCause {
    /// Every host failed in one tick.
    ///
    /// The cause may be the process authority rather than storage; `class` and
    /// `diagnostic`, taken from one of the failures, say which.
    EveryHostFailed {
        /// Hosts and records failing, including backed-off hosts.
        failing: usize,
        /// The class of one of the failures.
        class: FailureClass,
        /// The diagnostic of one of the failures.
        diagnostic: String,
    },
    /// The tick failed as a whole, for example because the registry could not
    /// be listed. The daemon stops after reporting this.
    TickFailed(ControlPlaneError),
}

/// One thing worth telling an operator.
///
/// Host names are validated, and diagnostics are bounded and free of control
/// characters. No record bytes and no unusable keys appear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReconcileEvent {
    /// A host started failing, or now fails differently.
    HostFailing {
        /// The failing host.
        host: HostName,
        /// What failed.
        class: FailureClass,
        /// Why.
        diagnostic: String,
    },
    /// A host that was reported failing no longer is.
    HostRecovered {
        /// The recovered host.
        host: HostName,
        /// Attempts that failed during the run that just ended.
        failed_attempts: u64,
    },
    /// The periodic repeat for a host that is still failing, or that changed
    /// state more often than it was reported.
    HostSummary {
        /// The host.
        host: HostName,
        /// What is failing now, or `None` if it is healthy now.
        failing: Option<FailureClass>,
        /// Failed attempts in the current run.
        failed_attempts: u64,
        /// Transitions left unreported in this window.
        suppressed: u64,
    },
    /// A registry record with an unusable key, so it names no host.
    UnreadableRecord {
        /// Why it could not be read.
        diagnostic: String,
    },
    /// The periodic count of records that are still unreadable.
    UnreadableRecordsRemain {
        /// How many.
        count: usize,
    },
    /// No record is unreadable any more.
    UnreadableRecordsCleared,
    /// Replaces the per-host events while nothing at all is succeeding.
    StorageUnhealthy(StorageCause),
    /// A host succeeded again after [`Self::StorageUnhealthy`].
    StorageRecovered,
}

/// Where reconcile events go.
///
/// The runtime is handed one at construction. It does not write to standard
/// error or any global logger itself: that is the composing program's choice.
pub trait ReconcileObserver: Send + Sync {
    /// Record one event. Must not panic: it runs on the scheduler thread.
    fn observe(&self, event: &ReconcileEvent);
}

/// The part of a [`ReconcileReport`] the tracker looks at.
#[derive(Debug, Default)]
pub(crate) struct Tick {
    pub(crate) failed: Vec<(HostName, FailureClass, String)>,
    pub(crate) succeeded: Vec<HostName>,
    pub(crate) backed_off: Vec<HostName>,
    pub(crate) unreadable: Vec<String>,
}

impl From<&ReconcileReport> for Tick {
    fn from(report: &ReconcileReport) -> Self {
        let mut tick = Self {
            backed_off: report.backed_off().to_vec(),
            unreadable: report
                .unreadable_records()
                .iter()
                .map(|record| record.diagnostic().to_string())
                .collect(),
            ..Self::default()
        };
        for outcome in report.outcomes() {
            let host = outcome.host_name().clone();
            match (outcome.action(), outcome.failure_class()) {
                (ReconcileAction::Failed, Some(class)) => tick.failed.push((
                    host,
                    class,
                    outcome.diagnostic().unwrap_or_default().to_string(),
                )),
                _ => tick.succeeded.push(host),
            }
        }
        tick
    }
}

/// What the tracker remembers about one host.
#[derive(Debug, Default)]
struct Tracked {
    /// The truth as of the last attempt: what is failing, if anything.
    failing: Option<FailureClass>,
    /// What the observer was last told. It lags `failing` while events are
    /// being withheld (storage down, or the window's budget spent).
    announced: Option<FailureClass>,
    failed_attempts: u64,
    transitions: u32,
    suppressed: u64,
}

impl Tracked {
    /// Spend one of this window's transition events, if any are left.
    fn may_report(&mut self) -> bool {
        let allowed = self.transitions < MAX_TRANSITIONS_PER_WINDOW;
        if allowed {
            self.transitions += 1;
        }
        allowed
    }
}

/// Turns a stream of ticks into the few events worth reporting.
///
/// Memory is bounded by the registry: a host that leaves the report (and was
/// not merely backed off) is dropped, and the registry lists at most 4096.
#[derive(Debug, Default)]
pub(crate) struct ReportTracker {
    hosts: BTreeMap<HostName, Tracked>,
    /// Diagnostics of the unreadable records last reported, sorted. The records
    /// have no names, so this multiset is the only identity they have.
    unreadable: Vec<String>,
    /// Set while nothing is succeeding; kept so the summary can repeat it.
    storage: Option<StorageCause>,
    ticks: u32,
}

impl ReportTracker {
    pub(crate) fn observe(&mut self, tick: &Tick) -> Vec<ReconcileEvent> {
        let mut events = Vec::new();
        self.observe_storage(tick, &mut events);
        // While storage is down the single signal stands for every host.
        let quiet = self.storage.is_some();

        for (host, class, diagnostic) in &tick.failed {
            let tracked = self.hosts.entry(host.clone()).or_default();
            let changed = tracked.failing != Some(*class);
            tracked.failing = Some(*class);
            tracked.failed_attempts = tracked.failed_attempts.saturating_add(1);
            if quiet || tracked.announced == Some(*class) {
                continue;
            }
            if tracked.may_report() {
                tracked.announced = Some(*class);
                events.push(ReconcileEvent::HostFailing {
                    host: host.clone(),
                    class: *class,
                    diagnostic: diagnostic.clone(),
                });
            } else if changed {
                tracked.suppressed += 1;
            }
        }

        for host in &tick.succeeded {
            let Some(tracked) = self.hosts.get_mut(host) else {
                continue;
            };
            if tracked.failing.take().is_none() {
                continue;
            }
            let failed_attempts = std::mem::take(&mut tracked.failed_attempts);
            if !tracked.may_report() {
                tracked.suppressed += 1;
            } else if tracked.announced.take().is_some() {
                events.push(ReconcileEvent::HostRecovered {
                    host: host.clone(),
                    failed_attempts,
                });
            }
        }

        // Deregistered hosts are forgotten without comment: the operator did
        // that. Backed-off hosts are still here.
        let listed: BTreeSet<&HostName> = tick
            .failed
            .iter()
            .map(|(host, _, _)| host)
            .chain(&tick.succeeded)
            .chain(&tick.backed_off)
            .collect();
        self.hosts.retain(|host, _| listed.contains(host));

        if !quiet {
            self.observe_unreadable(tick, &mut events);
        }
        self.ticks += 1;
        if self.ticks >= SUMMARY_TICKS {
            self.ticks = 0;
            self.summarise(&mut events);
        }
        events
    }

    /// Enter or leave the "nothing is working" state.
    ///
    /// It takes two or more failures: one broken host on a one-host machine is
    /// that host's problem. A tick that attempted nothing (all backed off) is
    /// no evidence either way and leaves the state alone.
    fn observe_storage(&mut self, tick: &Tick, events: &mut Vec<ReconcileEvent>) {
        if !tick.succeeded.is_empty() {
            if self.storage.take().is_some() {
                events.push(ReconcileEvent::StorageRecovered);
            }
            return;
        }
        let attempted = tick.failed.len() + tick.unreadable.len();
        let failing = attempted + tick.backed_off.len();
        if attempted == 0 || failing < 2 {
            return;
        }
        let (class, diagnostic) = match (tick.failed.first(), tick.unreadable.first()) {
            (Some((_, class, diagnostic)), _) => (*class, diagnostic.clone()),
            (None, Some(diagnostic)) => (FailureClass::CorruptRecord, diagnostic.clone()),
            (None, None) => return,
        };
        let cause = StorageCause::EveryHostFailed {
            failing,
            class,
            diagnostic,
        };
        if self.storage.is_none() {
            events.push(ReconcileEvent::StorageUnhealthy(cause.clone()));
        }
        self.storage = Some(cause);
    }

    fn observe_unreadable(&mut self, tick: &Tick, events: &mut Vec<ReconcileEvent>) {
        let mut current = tick.unreadable.clone();
        current.sort();
        if current == self.unreadable {
            return;
        }
        if current.is_empty() {
            events.push(ReconcileEvent::UnreadableRecordsCleared);
        }
        events.extend(
            current
                .iter()
                .take(MAX_UNREADABLE_EVENTS)
                .map(|diagnostic| ReconcileEvent::UnreadableRecord {
                    diagnostic: diagnostic.clone(),
                }),
        );
        self.unreadable = current;
    }

    /// Close a window: repeat what is still wrong, and give every host a fresh
    /// budget.
    fn summarise(&mut self, events: &mut Vec<ReconcileEvent>) {
        if let Some(cause) = &self.storage {
            events.push(ReconcileEvent::StorageUnhealthy(cause.clone()));
        }
        let quiet = self.storage.is_some();
        for (host, tracked) in &mut self.hosts {
            if !quiet && (tracked.failing.is_some() || tracked.suppressed > 0) {
                events.push(ReconcileEvent::HostSummary {
                    host: host.clone(),
                    failing: tracked.failing,
                    failed_attempts: tracked.failed_attempts,
                    suppressed: tracked.suppressed,
                });
                tracked.announced = tracked.failing;
            }
            tracked.transitions = 0;
            tracked.suppressed = 0;
        }
        if !quiet && !self.unreadable.is_empty() {
            events.push(ReconcileEvent::UnreadableRecordsRemain {
                count: self.unreadable.len(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(value: &str) -> HostName {
        HostName::new(value).unwrap()
    }

    fn failing(hosts: &[(&str, FailureClass)], succeeded: &[&str]) -> Tick {
        Tick {
            failed: hosts
                .iter()
                .map(|(host, class)| (name(host), *class, format!("{class} failed")))
                .collect(),
            succeeded: succeeded.iter().map(|host| name(host)).collect(),
            ..Tick::default()
        }
    }

    fn mail_fails(class: FailureClass) -> Tick {
        failing(&[("mail-host", class)], &["web-host"])
    }

    fn all_well() -> Tick {
        failing(&[], &["mail-host", "web-host"])
    }

    fn started(class: FailureClass) -> ReconcileEvent {
        ReconcileEvent::HostFailing {
            host: name("mail-host"),
            class,
            diagnostic: format!("{class} failed"),
        }
    }

    fn recovered(failed_attempts: u64) -> ReconcileEvent {
        ReconcileEvent::HostRecovered {
            host: name("mail-host"),
            failed_attempts,
        }
    }

    #[test]
    fn repeats_are_silent_and_changes_and_recovery_are_reported() {
        let mut tracker = ReportTracker::default();
        let inspect = FailureClass::Inspect;
        assert_eq!(tracker.observe(&mail_fails(inspect)), [started(inspect)]);
        for _ in 0..100 {
            assert_eq!(tracker.observe(&mail_fails(inspect)), []);
        }
        let stop = FailureClass::Stop;
        assert_eq!(tracker.observe(&mail_fails(stop)), [started(stop)]);
        // A skipped host is neither recovered nor gone.
        let skipped = Tick {
            succeeded: vec![name("web-host")],
            backed_off: vec![name("mail-host")],
            ..Tick::default()
        };
        assert_eq!(tracker.observe(&skipped), []);
        assert_eq!(tracker.observe(&all_well()), [recovered(102)]);
        assert_eq!(tracker.observe(&all_well()), []);
    }

    #[test]
    fn a_summary_repeats_what_is_still_failing_with_a_count() {
        let mut tracker = ReportTracker::default();
        let mut events = Vec::new();
        for _ in 0..SUMMARY_TICKS * 2 {
            events.extend(tracker.observe(&mail_fails(FailureClass::Inspect)));
        }
        let summary = |failed_attempts| ReconcileEvent::HostSummary {
            host: name("mail-host"),
            failing: Some(FailureClass::Inspect),
            failed_attempts,
            suppressed: 0,
        };
        assert_eq!(
            events,
            [
                started(FailureClass::Inspect),
                summary(u64::from(SUMMARY_TICKS)),
                summary(u64::from(SUMMARY_TICKS) * 2),
            ]
        );
    }

    #[test]
    fn a_flapping_host_cannot_flood_the_observer() {
        let mut tracker = ReportTracker::default();
        let mut events = Vec::new();
        for tick in 0..SUMMARY_TICKS {
            events.extend(tracker.observe(&if tick % 2 == 0 {
                mail_fails(FailureClass::Inspect)
            } else {
                all_well()
            }));
        }
        assert_eq!(events.len(), MAX_TRANSITIONS_PER_WINDOW as usize + 1);
        assert_eq!(
            events.last(),
            Some(&ReconcileEvent::HostSummary {
                host: name("mail-host"),
                failing: None,
                failed_attempts: 0,
                suppressed: u64::from(SUMMARY_TICKS - MAX_TRANSITIONS_PER_WINDOW),
            })
        );
    }

    #[test]
    fn every_host_failing_is_one_storage_signal() {
        let mut tracker = ReportTracker::default();
        let outage = || {
            failing(
                &[
                    ("mail-host", FailureClass::Registry),
                    ("web-host", FailureClass::Registry),
                ],
                &[],
            )
        };
        assert_eq!(
            tracker.observe(&outage()),
            [ReconcileEvent::StorageUnhealthy(
                StorageCause::EveryHostFailed {
                    failing: 2,
                    class: FailureClass::Registry,
                    diagnostic: "registry failed".to_string(),
                }
            )]
        );
        assert_eq!(tracker.observe(&outage()), []);
        // All backed off: nothing was attempted, so nothing changed.
        let skipped = Tick {
            backed_off: vec![name("mail-host"), name("web-host")],
            ..Tick::default()
        };
        assert_eq!(tracker.observe(&skipped), []);
        // One comes back: the state ends, and the host still failing is now
        // named.
        let partial = failing(&[("mail-host", FailureClass::Registry)], &["web-host"]);
        assert_eq!(
            tracker.observe(&partial),
            [
                ReconcileEvent::StorageRecovered,
                started(FailureClass::Registry)
            ]
        );
    }

    #[test]
    fn one_failing_host_alone_is_not_a_storage_signal() {
        let mut tracker = ReportTracker::default();
        assert_eq!(
            tracker.observe(&failing(&[("mail-host", FailureClass::Inspect)], &[])),
            [started(FailureClass::Inspect)]
        );
    }

    #[test]
    fn unreadable_records_are_reported_on_change_and_when_cleared() {
        let mut tracker = ReportTracker::default();
        let damaged = || Tick {
            succeeded: vec![name("web-host")],
            unreadable: vec!["bad key".to_string()],
            ..Tick::default()
        };
        assert_eq!(
            tracker.observe(&damaged()),
            [ReconcileEvent::UnreadableRecord {
                diagnostic: "bad key".to_string()
            }]
        );
        assert_eq!(tracker.observe(&damaged()), []);
        assert_eq!(
            tracker.observe(&failing(&[], &["web-host"])),
            [ReconcileEvent::UnreadableRecordsCleared]
        );
    }
}
