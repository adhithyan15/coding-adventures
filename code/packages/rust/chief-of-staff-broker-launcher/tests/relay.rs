//! The relay against a broker the test plays in process, honest and not.
//! The daemon side is real: a `CallbackServer` over in-memory storage.

use std::collections::VecDeque;
use std::io::PipeReader;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chief_of_staff_broker_callbacks::Violation;
use chief_of_staff_broker_launcher::{
    start_relay_over, BrokerRelay, HostGone, PinnedBindingResolver, RelayConfig, RelayEnd,
    RelayRefused, ResponseSink,
};
use chief_of_staff_broker_protocol::{
    decode_to_broker, definition_digest, read_frame, Callback, CallbackOutcome, CallbackReply,
    FromBroker, ProtocolError, ToBroker,
};
use chief_of_staff_channel_crypto::{
    encrypt_message_with_header, plaintext_hash, ChannelId, ChannelMasterKey, KeyEpoch,
    MessageHeader, OriginatorSigningKey, Sequence,
};
use chief_of_staff_channel_endpoints::{
    AgentId, ChannelDefinition, ChannelDefinitionStore, MessageId, MessageMetadata,
    MessageMetadataError, MessageMetadataSource, OriginatorIdentity, ReceiverIdentity,
};
use chief_of_staff_channel_store::{ChannelState, ChannelStore};
use chief_of_staff_host_control_protocol::{
    ChannelBinding, ChannelBindingAccess, DataPlaneFailure, DataPlaneRequest, DataPlaneResponse,
    LaunchBindings, RequestId,
};
use chief_of_staff_pipeline_bindings::{HostPipelineBinding, PipelineId};
use chief_of_staff_service_registry::{HostName, HostRegistration, PackagePath, RestartPolicy};
use storage_core::{
    InMemoryStorageBackend, Revision, StorageBackend, StorageError, StorageLease,
    StorageListOptions, StoragePage, StoragePutInput, StorageRecord, StorageStat,
};

fn uuid_v7(tag: u8) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    bytes[0] = tag;
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    bytes
}

const REPORTS: u8 = 12;

fn channel() -> ChannelId {
    ChannelId(uuid_v7(REPORTS))
}

fn signing_key() -> OriginatorSigningKey {
    OriginatorSigningKey::from_seed([0x31; 32])
}

fn definition() -> ChannelDefinition {
    ChannelDefinition::new(
        channel(),
        OriginatorIdentity {
            agent_id: AgentId::new(b"weather".to_vec()).unwrap(),
            public_key: signing_key().public_key(),
        },
        vec![ReceiverIdentity {
            agent_id: AgentId::new(b"sink".to_vec()).unwrap(),
            public_key: [4; 32],
        }],
        1,
        KeyEpoch(0),
    )
    .unwrap()
}

fn binding() -> HostPipelineBinding {
    HostPipelineBinding::new(
        PipelineId::new(uuid_v7(1)).unwrap(),
        HostRegistration::new(
            HostName::new("weather").unwrap(),
            PackagePath::new("agents/weather.agent").unwrap(),
            [7; 32],
            RestartPolicy::OnFailure,
        ),
        AgentId::new(b"weather".to_vec()).unwrap(),
        LaunchBindings::new(
            vec![
                ChannelBinding::new("reports", ChannelBindingAccess::Write, uuid_v7(REPORTS))
                    .unwrap(),
            ],
            None,
        )
        .unwrap(),
    )
}

/// Mints metadata, optionally slowly: the daemon's own time, which the
/// broker's deadline must not be charged for.
struct Metadata {
    values: Mutex<VecDeque<MessageMetadata>>,
    delay: Duration,
}

impl MessageMetadataSource for Metadata {
    fn next_metadata(&self) -> Result<MessageMetadata, MessageMetadataError> {
        std::thread::sleep(self.delay);
        self.values
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| MessageMetadataError::new("exhausted"))
    }
}

/// Responses delivered to the host.
struct Sink(SyncSender<DataPlaneResponse>, bool);

impl ResponseSink for Sink {
    fn deliver(&mut self, response: DataPlaneResponse) -> Result<(), HostGone> {
        if self.1 {
            return Err(HostGone);
        }
        self.0.send(response).map_err(|_| HostGone)
    }
}

/// The broker, played by the test.
struct FakeBroker {
    from_relay: PipeReader,
    to_relay: SyncSender<Result<FromBroker, ProtocolError>>,
}

impl FakeBroker {
    fn next(&mut self) -> ToBroker {
        decode_to_broker(&read_frame(&mut self.from_relay).unwrap()).unwrap()
    }

    fn send(&self, frame: FromBroker) {
        self.to_relay.send(Ok(frame)).unwrap();
    }

    /// Make a callback and return its outcome.
    fn call(&mut self, callback_id: u32, request_id: RequestId, call: Callback) -> CallbackOutcome {
        self.send(FromBroker::Callback {
            callback_id,
            request_id,
            call,
        });
        match self.next() {
            ToBroker::CallbackResult {
                callback_id: answered,
                outcome,
            } => {
                assert_eq!(answered, callback_id);
                outcome
            }
            other => panic!("expected a callback result, got {other:?}"),
        }
    }
}

struct Rig {
    relay: BrokerRelay,
    broker: FakeBroker,
    delivered: Receiver<DataPlaneResponse>,
}

fn new_rig(deadline: Duration, metadata_delay: Duration, host_gone: bool) -> Rig {
    let backend = Arc::new(InMemoryStorageBackend::new());
    rig_over(backend, deadline, metadata_delay, host_gone)
}

fn rig_over(
    backend: Arc<dyn StorageBackend>,
    deadline: Duration,
    metadata_delay: Duration,
    host_gone: bool,
) -> Rig {
    ChannelDefinitionStore::new(&*backend)
        .create(&definition())
        .unwrap();
    let metadata = Arc::new(Metadata {
        values: Mutex::new(
            (1..=5)
                .map(|n| MessageMetadata {
                    message_id: MessageId::from_uuid_v7(uuid_v7(100 + n)).unwrap(),
                    timestamp_ns: u64::from(n),
                })
                .collect(),
        ),
        delay: metadata_delay,
    });
    let (to_relay, frames) = mpsc::sync_channel(4);
    let (from_relay, to_broker) = std::io::pipe().unwrap();
    let (delivered_tx, delivered) = mpsc::sync_channel(4);
    let relay = start_relay_over(
        Box::new(to_broker),
        frames,
        backend,
        metadata,
        Box::new(PinnedBindingResolver::new(|| Some(binding()), &binding())),
        Box::new(Sink(delivered_tx, host_gone)),
        RelayConfig { deadline },
    )
    .unwrap();
    Rig {
        relay,
        broker: FakeBroker {
            from_relay,
            to_relay,
        },
        delivered,
    }
}

fn publish(n: u64) -> DataPlaneRequest {
    DataPlaneRequest::Publish {
        id: RequestId::new(n).unwrap(),
        channel_id: uuid_v7(REPORTS),
        content_type: "text/plain".to_owned(),
        payload: b"sunny".to_vec(),
    }
}

fn published(n: u64) -> DataPlaneResponse {
    DataPlaneResponse::Published {
        id: RequestId::new(n).unwrap(),
        message_id: uuid_v7(101),
        sequence: 0,
        timestamp_ns: 1,
    }
}

/// Wait for the relay to end, and say why.
fn ended(relay: &BrokerRelay) -> RelayEnd {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(end) = relay.ended() {
            return end;
        }
        assert!(Instant::now() < deadline, "the relay did not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

const LONG: Duration = Duration::from_secs(10);

#[test]
fn an_honest_broker_s_response_reaches_the_host_and_the_relay_goes_on() {
    let mut rig = new_rig(LONG, Duration::ZERO, false);
    for n in 1..=2 {
        rig.relay.relay(publish(n)).unwrap();
        let ToBroker::Request(request) = rig.broker.next() else {
            panic!("no request")
        };
        assert_eq!(request, publish(n));
        let outcome = rig.broker.call(
            1,
            request.id(),
            Callback::LoadDefinition {
                channel_id: channel(),
            },
        );
        assert!(matches!(
            outcome,
            CallbackOutcome::Ok(CallbackReply::Definition(_))
        ));
        rig.broker.send(FromBroker::Response(published(n)));
        assert_eq!(rig.delivered.recv_timeout(LONG).unwrap(), published(n));
    }
    // A failure is a response like any other.
    rig.relay.relay(publish(3)).unwrap();
    rig.broker.next();
    let failed = DataPlaneResponse::Failed {
        id: RequestId::new(3).unwrap(),
        failure: DataPlaneFailure::Unauthorized,
    };
    rig.broker.send(FromBroker::Response(failed.clone()));
    assert_eq!(rig.delivered.recv_timeout(LONG).unwrap(), failed);
    assert_eq!(rig.relay.ended(), None);
    drop(rig.broker);
    assert!(rig.relay.stop());
}

#[test]
fn a_violating_callback_ends_the_relay_and_nothing_reaches_the_host() {
    let mut rig = new_rig(LONG, Duration::ZERO, false);
    rig.relay.relay(publish(1)).unwrap();
    rig.broker.next();
    rig.broker.send(FromBroker::Callback {
        callback_id: 1,
        request_id: RequestId::new(1).unwrap(),
        call: Callback::LoadDefinition {
            channel_id: ChannelId(uuid_v7(99)),
        },
    });
    assert_eq!(
        ended(&rig.relay),
        RelayEnd::Violation(Violation::WrongChannel)
    );
    assert!(rig.delivered.try_recv().is_err());
    // Ended: a further request is refused.
    assert_eq!(rig.relay.relay(publish(2)), Err(RelayRefused::Gone));
}

#[test]
fn a_broker_that_never_answers_misses_its_deadline() {
    let mut rig = new_rig(Duration::from_millis(200), Duration::ZERO, false);
    rig.relay.relay(publish(1)).unwrap();
    rig.broker.next();
    assert_eq!(ended(&rig.relay), RelayEnd::Deadline);
}

#[test]
fn the_deadline_does_not_charge_the_broker_for_the_daemon_s_time() {
    // The daemon takes 400 ms to mint metadata; the broker's deadline is
    // 300 ms. The broker itself is quick, so it must not be ended.
    let mut rig = new_rig(
        Duration::from_millis(300),
        Duration::from_millis(400),
        false,
    );
    rig.relay.relay(publish(1)).unwrap();
    rig.broker.next();
    let outcome = rig.broker.call(
        1,
        RequestId::new(1).unwrap(),
        Callback::ReserveAppend {
            channel_id: channel(),
            definition_digest: definition_digest(&definition()),
            content_type: "text/plain".to_owned(),
            plaintext_hash: plaintext_hash(b"sunny"),
        },
    );
    assert!(
        matches!(outcome, CallbackOutcome::Ok(CallbackReply::Reserved(_))),
        "{outcome:?}"
    );
    rig.broker.send(FromBroker::Response(published(1)));
    assert_eq!(rig.delivered.recv_timeout(LONG).unwrap(), published(1));
    assert_eq!(rig.relay.ended(), None);

    // The broker's own slowness is charged. It answers five deadlines
    // late, not one third of one: the relay's clock starts when it queues
    // the request, and its timed wait can wake late on a loaded runner
    // (macOS coalesces timers), so a narrow margin let the late response
    // win the race on macOS CI.
    rig.relay.relay(publish(2)).unwrap();
    rig.broker.next();
    std::thread::sleep(Duration::from_millis(1500));
    // Too late: the relay has already ended, so this may find no one.
    let _ = rig
        .broker
        .to_relay
        .send(Ok(FromBroker::Response(published(2))));
    assert_eq!(ended(&rig.relay), RelayEnd::Deadline);
    assert!(rig.delivered.try_recv().is_err());
}

#[test]
fn a_response_that_does_not_answer_the_request_ends_the_relay() {
    for wrong in [
        // Another request's id.
        published(9),
        // The right id, the wrong operation.
        DataPlaneResponse::Acknowledged {
            id: RequestId::new(1).unwrap(),
            sequence: 0,
        },
    ] {
        let mut rig = new_rig(LONG, Duration::ZERO, false);
        rig.relay.relay(publish(1)).unwrap();
        rig.broker.next();
        rig.broker.send(FromBroker::Response(wrong));
        assert_eq!(ended(&rig.relay), RelayEnd::BadResponse);
        assert!(rig.delivered.try_recv().is_err());
    }
}

#[test]
fn a_broken_frame_an_unexpected_ready_or_an_exit_ends_the_relay() {
    let mut rig = new_rig(LONG, Duration::ZERO, false);
    rig.relay.relay(publish(1)).unwrap();
    rig.broker.next();
    rig.broker
        .to_relay
        .send(Err(ProtocolError::Malformed))
        .unwrap();
    assert_eq!(ended(&rig.relay), RelayEnd::Protocol);

    let mut rig = new_rig(LONG, Duration::ZERO, false);
    rig.relay.relay(publish(1)).unwrap();
    rig.broker.next();
    rig.broker.send(FromBroker::Ready {
        public_keys: Vec::new(),
    });
    assert_eq!(ended(&rig.relay), RelayEnd::Protocol);

    let mut rig = new_rig(LONG, Duration::ZERO, false);
    rig.relay.relay(publish(1)).unwrap();
    rig.broker.next();
    drop(rig.broker.to_relay);
    assert_eq!(ended(&rig.relay), RelayEnd::Exited);
}

#[test]
fn a_host_that_is_gone_ends_the_relay() {
    let mut rig = new_rig(LONG, Duration::ZERO, true);
    rig.relay.relay(publish(1)).unwrap();
    rig.broker.next();
    rig.broker.send(FromBroker::Response(published(1)));
    assert_eq!(ended(&rig.relay), RelayEnd::HostGone);
}

#[test]
fn a_non_channel_request_is_never_relayed() {
    let rig = new_rig(LONG, Duration::ZERO, false);
    rig.relay
        .relay(DataPlaneRequest::ListModelTools {
            id: RequestId::new(1).unwrap(),
        })
        .unwrap();
    assert_eq!(ended(&rig.relay), RelayEnd::Protocol);
}

#[test]
fn only_one_request_waits_behind_the_one_in_flight() {
    let mut rig = new_rig(LONG, Duration::ZERO, false);
    rig.relay.relay(publish(1)).unwrap();
    rig.broker.next();
    // One may queue; an honest host never sends even that.
    rig.relay.relay(publish(2)).unwrap();
    assert_eq!(rig.relay.relay(publish(3)), Err(RelayRefused::Busy));
}

#[test]
fn a_broker_that_stops_reading_cannot_stall_the_relay() {
    // A request larger than the pipe's buffer, to a broker that never reads
    // it. The write cannot complete, but the relay only queued it, so the
    // deadline still runs and ends it.
    let rig = new_rig(Duration::from_millis(300), Duration::ZERO, false);
    rig.relay
        .relay(DataPlaneRequest::Publish {
            id: RequestId::new(1).unwrap(),
            channel_id: uuid_v7(REPORTS),
            content_type: "application/octet-stream".to_owned(),
            payload: vec![0; 256 * 1024],
        })
        .unwrap();
    assert_eq!(ended(&rig.relay), RelayEnd::Deadline);
    // The broker side is still holding its end, unread: the writer thread
    // is stuck in its write, and the relay ended anyway.
    drop(rig.broker);
}

// ---- a reservation a request leaves open (issue #22151) -------------------

/// In-memory storage with a fault the test switches on, standing in for a
/// full disk or a locked file.
#[derive(Default)]
struct Faulty {
    inner: InMemoryStorageBackend,
    /// Every put fails and writes nothing.
    refuse_puts: AtomicBool,
    /// The next put is written, then reports a failure.
    lose_next_put_ack: AtomicBool,
    puts: AtomicUsize,
}

fn disk_fault() -> StorageError {
    StorageError::Backend {
        message: "injected fault".to_owned(),
    }
}

impl StorageBackend for Faulty {
    fn initialize(&self) -> Result<(), StorageError> {
        self.inner.initialize()
    }
    fn get(&self, namespace: &str, key: &str) -> Result<Option<StorageRecord>, StorageError> {
        self.inner.get(namespace, key)
    }
    fn put(&self, input: StoragePutInput) -> Result<StorageRecord, StorageError> {
        if self.refuse_puts.load(Ordering::SeqCst) {
            return Err(disk_fault());
        }
        self.puts.fetch_add(1, Ordering::SeqCst);
        let record = self.inner.put(input)?;
        if self.lose_next_put_ack.swap(false, Ordering::SeqCst) {
            return Err(disk_fault());
        }
        Ok(record)
    }
    fn delete(
        &self,
        namespace: &str,
        key: &str,
        if_revision: Option<&Revision>,
    ) -> Result<(), StorageError> {
        self.inner.delete(namespace, key, if_revision)
    }
    fn list(
        &self,
        namespace: &str,
        options: StorageListOptions,
    ) -> Result<StoragePage, StorageError> {
        self.inner.list(namespace, options)
    }
    fn stat(&self, namespace: &str, key: &str) -> Result<Option<StorageStat>, StorageError> {
        self.inner.stat(namespace, key)
    }
    fn acquire_lease(&self, name: &str, ttl_ms: u64) -> Result<Option<StorageLease>, StorageError> {
        self.inner.acquire_lease(name, ttl_ms)
    }
}

fn faulty_rig() -> (Arc<Faulty>, Rig) {
    let backend = Arc::new(Faulty::default());
    let rig = rig_over(backend.clone(), LONG, Duration::ZERO, false);
    (backend, rig)
}

fn state(backend: &Faulty) -> ChannelState {
    ChannelStore::new(backend, channel()).state().unwrap()
}

/// Relay a publish and take it as the broker.
fn take(rig: &mut Rig, n: u64) {
    rig.relay.relay(publish(n)).unwrap();
    assert_eq!(rig.broker.next(), ToBroker::Request(publish(n)));
}

fn reserve_call() -> Callback {
    Callback::ReserveAppend {
        channel_id: channel(),
        definition_digest: definition_digest(&definition()),
        content_type: "text/plain".to_owned(),
        plaintext_hash: plaintext_hash(b"sunny"),
    }
}

fn reserve(rig: &mut Rig, n: u64) -> MessageHeader {
    match rig
        .broker
        .call(1, RequestId::new(n).unwrap(), reserve_call())
    {
        CallbackOutcome::Ok(CallbackReply::Reserved(header)) => header,
        other => panic!("expected a reservation, got {other:?}"),
    }
}

fn commit_call(header: MessageHeader) -> Callback {
    let cmk = ChannelMasterKey::from_bytes([0xa5; 32]);
    Callback::CommitAppend {
        channel_id: channel(),
        definition_digest: definition_digest(&definition()),
        message: encrypt_message_with_header(header, b"sunny", &cmk, &signing_key()).unwrap(),
    }
}

fn abandon_call(sequence: u64) -> Callback {
    Callback::AbandonAppend {
        channel_id: channel(),
        sequence,
    }
}

/// The broker gives up on request `n`, and the host is told.
fn answer_failed(rig: &mut Rig, n: u64) {
    let failed = DataPlaneResponse::Failed {
        id: RequestId::new(n).unwrap(),
        failure: DataPlaneFailure::Unavailable,
    };
    rig.broker.send(FromBroker::Response(failed.clone()));
    assert_eq!(rig.delivered.recv_timeout(LONG).unwrap(), failed);
}

/// Request `n`: reserve, then have both the commit and the abandon refused
/// by a storage fault, which is left switched on.
fn refuse_commit_and_abandon(backend: &Faulty, rig: &mut Rig, n: u64) -> MessageHeader {
    take(rig, n);
    let header = reserve(rig, n);
    let id = RequestId::new(n).unwrap();
    backend.refuse_puts.store(true, Ordering::SeqCst);
    for (callback_id, call) in [
        (2, commit_call(header.clone())),
        (3, abandon_call(header.fields().sequence().0)),
    ] {
        let outcome = rig.broker.call(callback_id, id, call);
        assert!(
            matches!(outcome, CallbackOutcome::Refused { .. }),
            "{outcome:?}"
        );
    }
    header
}

#[test]
fn a_refused_abandon_is_made_good_when_the_request_ends() {
    let (backend, mut rig) = faulty_rig();
    refuse_commit_and_abandon(&backend, &mut rig, 1);
    // The fault passes before the broker answers.
    backend.refuse_puts.store(false, Ordering::SeqCst);
    answer_failed(&mut rig, 1);
    assert_eq!(state(&backend).pending_header, None);
    // The next turn works, at the next sequence.
    take(&mut rig, 2);
    assert_eq!(reserve(&mut rig, 2).fields().sequence(), Sequence(1));
}

#[test]
fn a_fault_that_outlasts_the_request_is_retried_before_later_ones() {
    let (backend, mut rig) = faulty_rig();
    refuse_commit_and_abandon(&backend, &mut rig, 1);
    answer_failed(&mut rig, 1);
    // Still down: the channel stays refused, and nothing is lost track of.
    take(&mut rig, 2);
    assert!(matches!(
        rig.broker
            .call(1, RequestId::new(2).unwrap(), reserve_call()),
        CallbackOutcome::Refused { .. }
    ));
    answer_failed(&mut rig, 2);
    assert!(state(&backend).pending_header.is_some());
    // Healed. No restart: the next turn gets a reservation.
    backend.refuse_puts.store(false, Ordering::SeqCst);
    take(&mut rig, 3);
    assert_eq!(reserve(&mut rig, 3).fields().sequence(), Sequence(1));
}

#[test]
fn a_later_request_cannot_commit_the_append_that_was_left_open() {
    let (backend, mut rig) = faulty_rig();
    let header = refuse_commit_and_abandon(&backend, &mut rig, 1);
    answer_failed(&mut rig, 1);
    take(&mut rig, 2);
    rig.broker.send(FromBroker::Callback {
        callback_id: 1,
        request_id: RequestId::new(2).unwrap(),
        call: commit_call(header),
    });
    assert_eq!(
        ended(&rig.relay),
        RelayEnd::Violation(Violation::AppendOutOfOrder)
    );
}

#[test]
fn a_broker_that_asked_to_abandon_cannot_commit_after_all() {
    let (backend, mut rig) = faulty_rig();
    take(&mut rig, 1);
    let header = reserve(&mut rig, 1);
    backend.refuse_puts.store(true, Ordering::SeqCst);
    let id = RequestId::new(1).unwrap();
    assert!(matches!(
        rig.broker.call(2, id, abandon_call(0)),
        CallbackOutcome::Refused { .. }
    ));
    backend.refuse_puts.store(false, Ordering::SeqCst);
    rig.broker.send(FromBroker::Callback {
        callback_id: 3,
        request_id: id,
        call: commit_call(header),
    });
    assert_eq!(
        ended(&rig.relay),
        RelayEnd::Violation(Violation::AppendOutOfOrder)
    );
}

#[test]
fn a_reservation_the_broker_simply_forgets_is_given_back() {
    let (backend, mut rig) = faulty_rig();
    take(&mut rig, 1);
    reserve(&mut rig, 1);
    answer_failed(&mut rig, 1);
    assert_eq!(state(&backend).pending_header, None);
}

#[test]
fn a_reservation_written_but_reported_as_failed_is_given_back() {
    let (backend, mut rig) = faulty_rig();
    // The first reservation also creates the channel state, so do that
    // first; the fault must hit the reservation itself.
    ChannelStore::new(&*backend, channel())
        .initialize()
        .unwrap();
    take(&mut rig, 1);
    backend.lose_next_put_ack.store(true, Ordering::SeqCst);
    assert!(matches!(
        rig.broker
            .call(1, RequestId::new(1).unwrap(), reserve_call()),
        CallbackOutcome::Refused { .. }
    ));
    assert!(state(&backend).pending_header.is_some(), "the write landed");
    // A second attempt, refused behind the first, must not make the daemon
    // forget which reservation is its own.
    assert!(matches!(
        rig.broker
            .call(2, RequestId::new(1).unwrap(), reserve_call()),
        CallbackOutcome::Refused { .. }
    ));
    answer_failed(&mut rig, 1);
    assert_eq!(state(&backend).pending_header, None);
}

#[test]
fn another_writer_s_reservation_is_left_alone() {
    let (backend, mut rig) = faulty_rig();
    take(&mut rig, 1);
    reserve(&mut rig, 1);
    // The broker's own reservation is abandoned and another's made, before
    // the response: the relay must not give the other one back.
    let store = ChannelStore::new(&*backend, channel());
    store.abandon_pending().unwrap();
    let other = store
        .reserve_append(
            chief_of_staff_channel_store::AppendRequest {
                message_id: uuid_v7(200),
                timestamp_ns: 9,
                originator_id: b"weather".to_vec(),
                key_epoch: KeyEpoch(0),
                content_type: "text/plain".to_owned(),
            },
            b"other",
        )
        .unwrap();
    answer_failed(&mut rig, 1);
    assert_eq!(state(&backend).pending_header, Some(other));
}

/// Negative control: a publish that commits, and one that abandons, leave
/// the relay nothing to do.
#[test]
fn the_normal_commit_and_abandon_paths_write_nothing_more() {
    let (backend, mut rig) = faulty_rig();
    take(&mut rig, 1);
    let header = reserve(&mut rig, 1);
    let id = RequestId::new(1).unwrap();
    assert!(matches!(
        rig.broker.call(2, id, commit_call(header)),
        CallbackOutcome::Ok(CallbackReply::Committed { sequence: 0 })
    ));
    let puts = backend.puts.load(Ordering::SeqCst);
    rig.broker.send(FromBroker::Response(published(1)));
    assert_eq!(rig.delivered.recv_timeout(LONG).unwrap(), published(1));
    assert_eq!(backend.puts.load(Ordering::SeqCst), puts);

    take(&mut rig, 2);
    reserve(&mut rig, 2);
    assert!(matches!(
        rig.broker
            .call(2, RequestId::new(2).unwrap(), abandon_call(1)),
        CallbackOutcome::Ok(CallbackReply::Abandoned { abandoned: true })
    ));
    let puts = backend.puts.load(Ordering::SeqCst);
    answer_failed(&mut rig, 2);
    assert_eq!(backend.puts.load(Ordering::SeqCst), puts);
    assert_eq!(state(&backend).pending_header, None);
}

// ---- a relay that ends early (security review of #22151) ------------------

/// How a broker can stop cooperating while it holds a reservation.
#[derive(Clone, Copy, Debug)]
enum Leaves {
    Exits,
    Violates,
    SendsABrokenFrame,
    Stalls,
}

#[test]
fn a_relay_that_ends_mid_request_gives_the_reservation_back() {
    for leaves in [
        Leaves::Exits,
        Leaves::Violates,
        Leaves::SendsABrokenFrame,
        Leaves::Stalls,
    ] {
        let backend = Arc::new(Faulty::default());
        let deadline = match leaves {
            Leaves::Stalls => Duration::from_millis(500),
            _ => LONG,
        };
        let mut rig = rig_over(backend.clone(), deadline, Duration::ZERO, false);
        take(&mut rig, 1);
        reserve(&mut rig, 1);
        let expected = match leaves {
            Leaves::Exits => {
                // Dropping the only sender is the broker's output closing.
                let (unused, _) = mpsc::sync_channel(1);
                drop(std::mem::replace(&mut rig.broker.to_relay, unused));
                RelayEnd::Exited
            }
            Leaves::Violates => {
                rig.broker.send(FromBroker::Callback {
                    callback_id: 2,
                    request_id: RequestId::new(1).unwrap(),
                    call: reserve_call(),
                });
                RelayEnd::Violation(Violation::AppendOutOfOrder)
            }
            Leaves::SendsABrokenFrame => {
                rig.broker
                    .to_relay
                    .send(Err(ProtocolError::Malformed))
                    .unwrap();
                RelayEnd::Protocol
            }
            Leaves::Stalls => RelayEnd::Deadline,
        };
        assert_eq!(ended(&rig.relay), expected, "{leaves:?}");
        // Joined, so the relay has finished its cleanup.
        assert!(rig.relay.stop(), "{leaves:?}");
        assert_eq!(state(&backend).pending_header, None, "{leaves:?}");
    }
}

#[test]
fn a_stopped_relay_tries_once_more_for_what_is_still_stuck() {
    let (backend, mut rig) = faulty_rig();
    refuse_commit_and_abandon(&backend, &mut rig, 1);
    answer_failed(&mut rig, 1);
    assert!(state(&backend).pending_header.is_some());
    // The fault passes, and no further request arrives before the stop.
    backend.refuse_puts.store(false, Ordering::SeqCst);
    assert!(rig.relay.stop());
    assert_eq!(state(&backend).pending_header, None);
}
