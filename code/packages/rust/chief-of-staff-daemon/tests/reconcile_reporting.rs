//! A reconcile failure, followed from the registry to the operator's log
//! (D18R R2c, #12138).
//!
//! Everything between is real: `OrchestratorCore` walking a registry, the
//! daemon API's lock, the runtime's scheduler and tracker, and the daemon's
//! line sink. Only the process authority, the clock and the writer are fakes,
//! each passed in.

use chief_of_staff_daemon::LineReconcileObserver;
use chief_of_staff_daemon_api::{
    BindAddress, ControlPlaneError, DaemonApi, Operation, SessionAuthorizer,
};
use chief_of_staff_daemon_runtime::{
    ChiefDaemonRuntime, ReconcileEvent, ReconcileObserver, ReconcileSchedule, StorageCause,
};
use chief_of_staff_orchestrator_core::{
    ChannelWiringAuthorizer, ChannelWiringRequest, OrchestratorCore, PipelineWiringAuthorizer,
    PipelineWiringRequest, TrustRequestContext,
};
use chief_of_staff_process_supervisor::MonotonicClock;
use chief_of_staff_service_reconciler::{
    FailureClass, HostSupervisor, ReconcileConfig, SupervisorObservation,
};
use chief_of_staff_service_registry::{
    DesiredState, HostName, HostRegistration, PackagePath, RestartPolicy,
};
use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use storage_core::{InMemoryStorageBackend, StorageBackend, StorageMetadata, StoragePutInput};
use websocket_runtime::{StopHandle, WebSocketServerOptions};

#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
type HostPlatform = transport_platform::bsd::KqueueTransportPlatform;
#[cfg(target_os = "linux")]
type HostPlatform = transport_platform::linux::EpollTransportPlatform;
#[cfg(target_os = "windows")]
type HostPlatform = transport_platform::windows::WindowsTransportPlatform;

struct FixedClock;

impl MonotonicClock for FixedClock {
    fn now_ns(&self) -> u64 {
        1_000
    }
}

struct AllowAll;

impl ChannelWiringAuthorizer for AllowAll {
    type Error = ();

    fn authorize(
        &mut self,
        _context: &TrustRequestContext,
        _request: ChannelWiringRequest<'_>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl PipelineWiringAuthorizer for AllowAll {
    type Error = ();

    fn authorize_pipeline(
        &mut self,
        _context: &TrustRequestContext,
        _request: PipelineWiringRequest<'_>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl SessionAuthorizer for AllowAll {
    type Session = ();
    type Error = ();

    fn authenticate(&self, _credential: &str) -> Result<Self::Session, Self::Error> {
        Ok(())
    }

    fn authorize(
        &self,
        _session: &Self::Session,
        _operation: Operation,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }

    fn requester_id<'a>(&self, _session: &'a Self::Session) -> &'a str {
        "operator:test"
    }
}

/// Fails to inspect the named hosts, reports the rest absent, and stops the
/// daemon after a set number of inspections.
struct FakeSupervisor {
    broken: Vec<&'static str>,
    inspections_left: usize,
    stop: Arc<OnceLock<StopHandle>>,
}

impl HostSupervisor for FakeSupervisor {
    type Error = &'static str;

    fn inspect(
        &mut self,
        registration: &HostRegistration,
    ) -> Result<SupervisorObservation, Self::Error> {
        self.inspections_left = self.inspections_left.saturating_sub(1);
        if self.inspections_left == 0 {
            if let Some(stop) = self.stop.get() {
                stop.stop();
            }
        }
        if self.broken.contains(&registration.host_name().as_str()) {
            Err("authority unavailable")
        } else {
            Ok(SupervisorObservation::absent())
        }
    }

    fn start(&mut self, _registration: &HostRegistration) -> Result<(), Self::Error> {
        Ok(())
    }

    fn is_active(&mut self, _host_name: &HostName) -> Result<bool, Self::Error> {
        Ok(false)
    }

    fn stop(&mut self, _host_name: &HostName) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[derive(Clone, Default)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl SharedBuffer {
    fn lines(&self) -> Vec<String> {
        String::from_utf8(self.0.lock().unwrap().clone())
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

impl Write for SharedBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Register `hosts`, serve until the supervisor has been asked `inspections`
/// times, and return what was logged.
fn logged(
    backend: Arc<InMemoryStorageBackend>,
    hosts: &[&str],
    broken: Vec<&'static str>,
    inspections: usize,
) -> Vec<String> {
    let stop = Arc::new(OnceLock::new());
    let core = OrchestratorCore::new(
        backend,
        FakeSupervisor {
            broken,
            inspections_left: inspections,
            stop: Arc::clone(&stop),
        },
        AllowAll,
        Arc::new(FixedClock),
        ReconcileConfig::new(1, 100).unwrap(),
    );
    for host in hosts {
        core.register_host(
            HostRegistration::new(
                HostName::new(*host).unwrap(),
                PackagePath::new(format!("agents/{host}.agent")).unwrap(),
                [7; 32],
                RestartPolicy::Never,
            ),
            DesiredState::Running,
        )
        .unwrap();
    }
    let log = SharedBuffer::default();
    let mut runtime = ChiefDaemonRuntime::bind(
        HostPlatform::new().unwrap(),
        BindAddress::Ip("127.0.0.1:0".parse().unwrap()),
        WebSocketServerOptions::default(),
        Arc::new(DaemonApi::new(core, AllowAll)),
        ReconcileSchedule::new(Duration::from_millis(1)).unwrap(),
        Arc::new(LineReconcileObserver::new(log.clone())),
    )
    .unwrap();
    assert!(stop.set(runtime.stop_handle()).is_ok());
    runtime.serve().unwrap();
    log.lines()
}

#[test]
fn a_failing_host_is_logged_once_however_often_it_fails() {
    // Forty inspections is well past the backoff threshold.
    let lines = logged(
        Arc::default(),
        &["mail-host", "web-host"],
        vec!["mail-host"],
        40,
    );
    assert_eq!(
        lines,
        ["chief daemon reconcile: host mail-host failing (inspect): authority unavailable"]
    );
}

#[test]
fn an_unreadable_record_is_logged_without_its_key_or_contents() {
    let backend = Arc::new(InMemoryStorageBackend::new());
    backend
        .put(
            StoragePutInput::new(
                "chief-service-registry",
                "hosts/NOT_A_HOST",
                "application/octet-stream",
                StorageMetadata::Object(Vec::new()),
                b"SECRET-bytes".to_vec(),
            )
            .unwrap(),
        )
        .unwrap();
    let lines = logged(backend, &["web-host"], Vec::new(), 5);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("chief daemon reconcile: unreadable registry record: "));
    assert!(!lines[0].contains("SECRET") && !lines[0].contains("NOT_A_HOST"));
}

#[test]
fn every_host_failing_is_logged_as_one_storage_signal() {
    let lines = logged(
        Arc::default(),
        &["mail-host", "web-host"],
        vec!["mail-host", "web-host"],
        20,
    );
    assert_eq!(
        lines,
        [
            "chief daemon reconcile: storage unhealthy: all 2 hosts and records \
          failing (inspect): authority unavailable"
        ]
    );
}

/// A monotonic clock that goes backwards after its first reading.
struct RegressingClock(AtomicU64);

impl MonotonicClock for RegressingClock {
    fn now_ns(&self) -> u64 {
        self.0.fetch_sub(1, Ordering::SeqCst)
    }
}

#[test]
fn a_regressing_clock_is_logged_as_itself_not_as_storage() {
    let core = OrchestratorCore::new(
        Arc::new(InMemoryStorageBackend::new()),
        FakeSupervisor {
            broken: Vec::new(),
            inspections_left: usize::MAX,
            stop: Arc::default(),
        },
        AllowAll,
        Arc::new(RegressingClock(AtomicU64::new(1_000))),
        ReconcileConfig::new(1, 100).unwrap(),
    );
    let log = SharedBuffer::default();
    let mut runtime = ChiefDaemonRuntime::bind(
        HostPlatform::new().unwrap(),
        BindAddress::Ip("127.0.0.1:0".parse().unwrap()),
        WebSocketServerOptions::default(),
        Arc::new(DaemonApi::new(core, AllowAll)),
        ReconcileSchedule::new(Duration::from_millis(1)).unwrap(),
        Arc::new(LineReconcileObserver::new(log.clone())),
    )
    .unwrap();
    assert!(runtime.serve().is_err());
    assert_eq!(
        log.lines(),
        ["chief daemon reconcile: reconciliation tick failed: the monotonic clock regressed"]
    );
}

#[test]
fn every_event_reads_as_one_line() {
    let log = SharedBuffer::default();
    let observer = LineReconcileObserver::new(log.clone());
    let host = HostName::new("mail-host").unwrap();
    for event in [
        ReconcileEvent::HostRecovered {
            host: host.clone(),
            failed_attempts: 3,
        },
        ReconcileEvent::HostSummary {
            host: host.clone(),
            failing: Some(FailureClass::Stop),
            failed_attempts: 9,
            suppressed: 2,
            suppressed_classes: vec![FailureClass::Inspect, FailureClass::Stop],
        },
        ReconcileEvent::HostSummary {
            host,
            failing: None,
            failed_attempts: 0,
            suppressed: 4,
            suppressed_classes: vec![FailureClass::Inspect],
        },
        ReconcileEvent::UnreadableRecordsRemain { count: 2 },
        ReconcileEvent::UnreadableRecordsCleared,
        ReconcileEvent::StorageUnhealthy(StorageCause::TickFailed(ControlPlaneError::Internal)),
        ReconcileEvent::StorageRecovered,
        ReconcileEvent::StorageCleared,
        ReconcileEvent::StorageSuppressed {
            unhealthy: true,
            suppressed: 5,
        },
        ReconcileEvent::TickFailed(ControlPlaneError::Conflict),
    ] {
        observer.observe(&event);
    }
    assert_eq!(
        log.lines(),
        [
            "chief daemon reconcile: host mail-host recovered after 3 failed attempts",
            "chief daemon reconcile: host mail-host still failing (stop): \
             9 failed attempts, 2 changes not logged (inspect, stop)",
            "chief daemon reconcile: host mail-host healthy now, 4 changes not logged (inspect)",
            "chief daemon reconcile: 2 registry records still unreadable",
            "chief daemon reconcile: no registry record is unreadable any more",
            "chief daemon reconcile: storage unhealthy: reconciliation tick failed (Internal)",
            "chief daemon reconcile: storage recovered",
            "chief daemon reconcile: storage signal cleared: fewer than two hosts \
             or records are still failing",
            "chief daemon reconcile: storage currently unhealthy, 5 changes not logged",
            "chief daemon reconcile: reconciliation tick failed: the monotonic clock \
             regressed",
        ]
    );
}
