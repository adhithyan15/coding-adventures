//! The daemon's sink for reconcile events (D18R R2c).
//!
//! One line per event, on standard error, which is where this daemon already
//! speaks and what a service manager (systemd's journal, launchd's log file)
//! already captures. The runtime decides *what* is worth saying and how often;
//! this only decides how it reads.
//!
//! Nothing secret can appear here: a host name is a validated identifier, a
//! class is a fixed word, and a diagnostic arrives bounded and stripped of
//! control characters.

use chief_of_staff_daemon_runtime::{ReconcileEvent, ReconcileObserver, StorageCause};
use std::io::Write;
use std::sync::Mutex;

/// Writes each reconcile event as one line to an injected writer.
#[derive(Debug)]
pub struct LineReconcileObserver<W> {
    writer: Mutex<W>,
}

impl<W: Write + Send> LineReconcileObserver<W> {
    /// Write events to `writer`; the daemon passes standard error.
    pub fn new(writer: W) -> Self {
        Self {
            writer: Mutex::new(writer),
        }
    }
}

impl<W: Write + Send> ReconcileObserver for LineReconcileObserver<W> {
    fn observe(&self, event: &ReconcileEvent) {
        let line = format!("chief daemon reconcile: {}\n", describe(event));
        let mut writer = self
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A log that cannot be written must not stop supervision, so the
        // failure is dropped. (`eprintln!` would panic here instead.)
        let _ = writer.write_all(line.as_bytes());
        let _ = writer.flush();
    }
}

fn describe(event: &ReconcileEvent) -> String {
    match event {
        ReconcileEvent::HostFailing {
            host,
            class,
            diagnostic,
        } => format!("host {host} failing ({class}): {diagnostic}"),
        ReconcileEvent::HostRecovered {
            host,
            failed_attempts,
        } => format!("host {host} recovered after {failed_attempts} failed attempts"),
        ReconcileEvent::HostSummary {
            host,
            failing: Some(class),
            failed_attempts,
            suppressed,
        } => format!(
            "host {host} still failing ({class}): {failed_attempts} failed attempts, \
             {suppressed} changes not logged"
        ),
        ReconcileEvent::HostSummary {
            host,
            failing: None,
            suppressed,
            ..
        } => format!("host {host} healthy now, {suppressed} changes not logged"),
        ReconcileEvent::UnreadableRecord { diagnostic } => {
            format!("unreadable registry record: {diagnostic}")
        }
        ReconcileEvent::UnreadableRecordsRemain { count } => {
            format!("{count} registry records still unreadable")
        }
        ReconcileEvent::UnreadableRecordsCleared => {
            "no registry record is unreadable any more".to_string()
        }
        ReconcileEvent::StorageUnhealthy(StorageCause::EveryHostFailed {
            failing,
            class,
            diagnostic,
        }) => format!(
            "storage unhealthy: all {failing} hosts and records failing ({class}): {diagnostic}"
        ),
        ReconcileEvent::StorageUnhealthy(StorageCause::TickFailed(error)) => {
            format!("storage unhealthy: reconciliation tick failed ({error:?})")
        }
        ReconcileEvent::StorageRecovered => "storage recovered".to_string(),
    }
}
