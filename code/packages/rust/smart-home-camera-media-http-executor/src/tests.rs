use super::*;
use smart_home_camera_media::{
    CameraMediaAccessRequest, CameraMediaClock, CameraMediaConnectionTarget,
    CameraMediaNonceError, CameraMediaNonceSource, CameraMediaPolicy,
    CameraMediaPrincipalSource, CameraMediaService,
};
use smart_home_core::{
    AgentId, Bridge, BridgeId, BridgeTransport, Capability, CapabilityGrant, CapabilityGrantId,
    CapabilityMode, Device, DeviceId, Entity, EntityKind, Health, IntegrationId, Metadata,
    PrivilegeTier, ProtocolIdentifier, ValueKind,
};
use smart_home_runtime::SmartHomeRuntime;
use std::cell::{Cell, RefCell};
use std::io::Cursor;
use std::net::TcpListener;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;

struct PanicConnector;

impl TlsConnector for PanicConnector {
    fn connect(
        &self,
        _host: &str,
        _port: u16,
        _config: &TlsConfig,
    ) -> Result<Box<dyn tls_platform::TlsStream>, tls_platform::TlsError> {
        panic!("TLS connector should not be reached")
    }

    fn connect_addr(
        &self,
        _server_name: &str,
        _address: SocketAddr,
        _config: &TlsConfig,
    ) -> Result<Box<dyn tls_platform::TlsStream>, tls_platform::TlsError> {
        panic!("TLS connector should not be reached")
    }
}

#[derive(Default)]
struct TlsCapture {
    connects: Vec<(String, SocketAddr, bool)>,
    request: Vec<u8>,
}

struct RecordingConnector {
    response: Vec<u8>,
    capture: Arc<Mutex<TlsCapture>>,
}

impl TlsConnector for RecordingConnector {
    fn connect(
        &self,
        _host: &str,
        _port: u16,
        _config: &TlsConfig,
    ) -> Result<Box<dyn tls_platform::TlsStream>, tls_platform::TlsError> {
        panic!("executor must use the reviewed socket path")
    }

    fn connect_addr(
        &self,
        server_name: &str,
        address: SocketAddr,
        config: &TlsConfig,
    ) -> Result<Box<dyn tls_platform::TlsStream>, tls_platform::TlsError> {
        self.capture.lock().unwrap().connects.push((
            server_name.to_string(),
            address,
            config.verify_mode == VerifyMode::Strict,
        ));
        Ok(Box::new(RecordingTlsStream {
            response: Cursor::new(self.response.clone()),
            capture: Arc::clone(&self.capture),
        }))
    }
}

struct RecordingTlsStream {
    response: Cursor<Vec<u8>>,
    capture: Arc<Mutex<TlsCapture>>,
}

impl Read for RecordingTlsStream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.response.read(buffer)
    }
}

impl Write for RecordingTlsStream {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.capture
            .lock()
            .unwrap()
            .request
            .extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl tls_platform::TlsStream for RecordingTlsStream {
    fn peer_certificates(&self) -> Result<Vec<Vec<u8>>, tls_platform::TlsError> {
        Ok(Vec::new())
    }

    fn negotiated_alpn(&self) -> Option<String> {
        Some("http/1.1".to_string())
    }

    fn negotiated_version(&self) -> tls_platform::TlsVersion {
        tls_platform::TlsVersion::Tls13
    }

    fn close_notify(&mut self) -> Result<(), tls_platform::TlsError> {
        Ok(())
    }

    fn summary(&self) -> tls_platform::TlsConnectionSummary {
        panic!("summary is not used by the executor")
    }
}

#[derive(Clone)]
struct TestClock(Rc<Cell<u64>>);

impl CameraMediaClock for TestClock {
    fn now_ms(&self) -> u64 {
        self.0.get()
    }
}

#[derive(Clone)]
struct TestPrincipal(Rc<RefCell<Option<AgentId>>>);

impl CameraMediaPrincipalSource for TestPrincipal {
    fn current_principal(&self) -> Option<AgentId> {
        self.0.borrow().clone()
    }
}

struct TestNonce(u8);

impl CameraMediaNonceSource for TestNonce {
    fn fill_nonce(&mut self, output: &mut [u8; 16]) -> Result<(), CameraMediaNonceError> {
        output.fill(self.0);
        self.0 = self.0.wrapping_add(1);
        Ok(())
    }
}

fn fixture_executor() -> CameraMediaHttpExecutor {
    CameraMediaHttpExecutor::new(
        Box::new(PanicConnector),
        TlsConfig::https_default(),
        CameraMediaHttpPolicy {
            allow_plaintext_loopback: true,
            ..CameraMediaHttpPolicy::default()
        },
    )
}

fn serve(responses: Vec<Vec<u8>>) -> (SocketAddr, Arc<Mutex<Vec<Vec<u8>>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&requests);
    thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 2048];
            loop {
                let count = stream.read(&mut buffer).unwrap();
                if count == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..count]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            captured.lock().unwrap().push(request);
            stream.write_all(&response).unwrap();
        }
    });
    (address, requests)
}

fn fixture_runtime() -> (SmartHomeRuntime, EntityId, AgentId) {
    let mut runtime = SmartHomeRuntime::default();
    let bridge_id = BridgeId::trusted("camera-bridge");
    let device_id = DeviceId::trusted("camera-device");
    let entity_id = EntityId::trusted("camera-entity");
    let principal_id = AgentId::trusted("dashboard-user");
    let mut bridge = Bridge::new(
        bridge_id.clone(),
        IntegrationId::trusted("onvif"),
        BridgeTransport::LanHttp,
    );
    bridge.health = Health::Online;
    runtime.upsert_bridge(bridge).unwrap();
    runtime
        .upsert_device(Device {
            device_id: device_id.clone(),
            bridge_id,
            manufacturer: "Fixture".to_string(),
            model: "Camera".to_string(),
            name: "Front Door".to_string(),
            serial: None,
            firmware_version: None,
            room_id: None,
            entity_ids: vec![entity_id.clone()],
            identifiers: Vec::<ProtocolIdentifier>::new(),
            health: Health::Online,
            metadata: Vec::<Metadata>::new(),
        })
        .unwrap();
    runtime
        .upsert_entity(Entity {
            entity_id: entity_id.clone(),
            device_id,
            kind: EntityKind::Camera,
            name: "Front Door".to_string(),
            capabilities: vec![Capability::new(
                CameraMediaKind::Snapshot.capability_id(),
                CapabilityMode::Command,
                ValueKind::Text,
            )],
            state: None,
            metadata: Vec::new(),
        })
        .unwrap();
    runtime
        .registry_mut()
        .upsert_capability_grant(CapabilityGrant::for_entity_capability(
            CapabilityGrantId::trusted("snapshot-grant"),
            principal_id.clone(),
            entity_id.clone(),
            CameraMediaKind::Snapshot.capability_id(),
            PrivilegeTier::HumanApproval,
            "user",
            1,
        ));
    (runtime, entity_id, principal_id)
}

#[test]
fn credentials_and_executor_debug_are_redacted() {
    let credentials = CameraMediaHttpCredentials::new("operator", "secret").unwrap();
    assert!(!format!("{credentials:?}").contains("operator"));
    assert!(!format!("{credentials:?}").contains("secret"));
    let mut executor = fixture_executor();
    executor
        .register_credentials(EntityId::trusted("camera.one"), credentials)
        .unwrap();
    let debug = format!("{executor:?}");
    assert!(!debug.contains("operator"));
    assert!(!debug.contains("secret"));
}

#[test]
fn credential_registration_requires_explicit_removal_before_replacement() {
    let entity_id = EntityId::trusted("camera.one");
    let mut executor = fixture_executor();
    executor
        .register_credentials(
            entity_id.clone(),
            CameraMediaHttpCredentials::new("operator", "first-secret").unwrap(),
        )
        .unwrap();
    assert_eq!(
        executor.register_credentials(
            entity_id.clone(),
            CameraMediaHttpCredentials::new("operator", "second-secret").unwrap(),
        ),
        Err(CameraMediaHttpCredentialError::CredentialAlreadyRegistered)
    );
    assert!(executor.unregister_credentials(&entity_id));
    executor
        .register_credentials(
            entity_id,
            CameraMediaHttpCredentials::new("operator", "second-secret").unwrap(),
        )
        .unwrap();
}

#[test]
fn https_uses_only_the_pinned_socket_and_forces_strict_tls_identity() {
    let image = vec![0xff, 0xd8, 0xff, 0xe0, 1];
    let response = [
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
            image.len()
        )
        .into_bytes(),
        image.clone(),
    ]
    .concat();
    let capture = Arc::new(Mutex::new(TlsCapture::default()));
    let connector = RecordingConnector {
        response,
        capture: Arc::clone(&capture),
    };
    let mut config = TlsConfig::https_default();
    config.verify_mode = VerifyMode::NoHostname;
    let executor = CameraMediaHttpExecutor::new(
        Box::new(connector),
        config,
        CameraMediaHttpPolicy::default(),
    );
    let entity_id = EntityId::trusted("camera.one");
    let address = "127.0.0.1:8443".parse().unwrap();
    let target = CameraMediaConnectionTarget::new("camera.local", address);
    assert_eq!(
        executor
            .fetch_snapshot_parts(
                &entity_id,
                "https://camera.local:8443/snapshot.jpg",
                Some(&target),
                64,
            )
            .unwrap(),
        image
    );
    let capture = capture.lock().unwrap();
    assert_eq!(
        capture.connects,
        vec![("camera.local".to_string(), address, true)]
    );
    let request = String::from_utf8_lossy(&capture.request);
    assert!(request.contains("Host: camera.local:8443"));
    assert!(!request.contains("Authorization:"));
}

#[test]
fn basic_fallback_authorization_is_zeroizing_and_correct() {
    let headers = vec![Header {
        name: "WWW-Authenticate".to_string(),
        value: "Basic realm=\"camera\"".to_string(),
    }];
    let selected = select_auth(&headers).unwrap();
    assert!(matches!(selected, SelectedAuth::Basic));
    let credentials = CameraMediaHttpCredentials::new("operator", "secret").unwrap();
    assert_eq!(
        authorization(&selected, &credentials, "/snapshot")
            .unwrap()
            .as_str(),
        "Basic b3BlcmF0b3I6c2VjcmV0"
    );
}

#[test]
fn digest_probe_prefers_sha256_and_delivers_one_bounded_snapshot() {
    let challenge = b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"camera\"\r\nWWW-Authenticate: Digest realm=\"camera\", nonce=\"server\", algorithm=SHA-256, qop=\"auth\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
    let image = vec![0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 4];
    let success = [
        format!("HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", image.len()).into_bytes(),
        image.clone(),
    ]
    .concat();
    let (address, requests) = serve(vec![challenge, success]);
    let uri = format!(
        "http://127.0.0.1:{}/snapshot.jpg?profile=main",
        address.port()
    );
    let target = CameraMediaConnectionTarget::new("127.0.0.1", address);
    let entity_id = EntityId::trusted("camera.one");
    let mut executor = fixture_executor();
    executor
        .register_credentials(
            entity_id.clone(),
            CameraMediaHttpCredentials::new("operator", "secret").unwrap(),
        )
        .unwrap();
    let bytes = executor
        .fetch_snapshot_parts(&entity_id, &uri, Some(&target), 64)
        .unwrap();
    assert_eq!(bytes.as_slice(), image.as_slice());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(!String::from_utf8_lossy(&requests[0]).contains("Authorization:"));
    let authenticated = String::from_utf8_lossy(&requests[1]);
    assert!(authenticated.contains("GET /snapshot.jpg?profile=main HTTP/1.1"));
    assert!(authenticated.contains("Authorization: Digest "));
    assert!(authenticated.contains("algorithm=SHA-256"));
    assert!(!authenticated.contains("secret"));
}

#[test]
fn real_loopback_redeems_one_public_broker_lease_without_exposing_endpoint() {
    let image = vec![0xff, 0xd8, 0xff, 0xe0, 7, 8, 9];
    let success = [
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            image.len()
        )
        .into_bytes(),
        image.clone(),
    ]
    .concat();
    let (address, requests) = serve(vec![success]);
    let uri = format!("http://127.0.0.1:{}/snapshot.jpg", address.port());
    let (runtime, entity_id, principal_id) = fixture_runtime();
    let mut service = CameraMediaService::new(
        CameraMediaPolicy {
            allow_plaintext_loopback: true,
            ..CameraMediaPolicy::default()
        },
        TestClock(Rc::new(Cell::new(10))),
        TestNonce(0x31),
        TestPrincipal(Rc::new(RefCell::new(Some(principal_id)))),
        fixture_executor(),
    );
    service
        .register_pinned_endpoint(
            entity_id.clone(),
            CameraMediaKind::Snapshot,
            uri.clone(),
            CameraMediaConnectionTarget::new("127.0.0.1", address),
        )
        .unwrap();
    let lease = service
        .issue_lease(
            &runtime,
            CameraMediaAccessRequest::new(
                entity_id,
                CameraMediaKind::Snapshot,
                "operator preview",
                500,
            ),
        )
        .unwrap();
    let delivery = service.deliver_lease(&runtime, &lease.lease_id).unwrap();
    assert_eq!(delivery.snapshot_bytes(), Some(image.as_slice()));
    assert_eq!(requests.lock().unwrap().len(), 1);
    let public = format!("{delivery:?}{:?}", service.snapshot());
    assert!(!public.contains(&uri));
}

#[test]
fn one_refreshed_digest_challenge_is_bounded_to_three_requests() {
    let first = b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"camera\", nonce=\"one\", algorithm=MD5, qop=\"auth\"\r\nContent-Length: 0\r\n\r\n".to_vec();
    let stale = b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"camera\", nonce=\"two\", algorithm=SHA-256, qop=\"auth\", stale=true\r\nContent-Length: 0\r\n\r\n".to_vec();
    let image = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 1];
    let success = [
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",
            image.len()
        )
        .into_bytes(),
        image,
    ]
    .concat();
    let (address, requests) = serve(vec![first, stale, success]);
    let uri = format!("http://127.0.0.1:{}/snapshot", address.port());
    let target = CameraMediaConnectionTarget::new("127.0.0.1", address);
    let entity_id = EntityId::trusted("camera.one");
    let mut executor = fixture_executor();
    executor
        .register_credentials(
            entity_id.clone(),
            CameraMediaHttpCredentials::new("operator", "secret").unwrap(),
        )
        .unwrap();
    assert!(executor
        .fetch_snapshot_parts(&entity_id, &uri, Some(&target), 64)
        .is_ok());
    assert_eq!(requests.lock().unwrap().len(), 3);
}

#[test]
fn rejects_redirects_non_images_and_oversized_bodies() {
    let redirect = b"HTTP/1.1 302 Found\r\nLocation: https://attacker.invalid/secret\r\nContent-Length: 0\r\n\r\n".to_vec();
    let html =
        b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 4\r\n\r\noops".to_vec();
    let oversized = b"HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: 9\r\n\r\n\xff\xd8\xff123456".to_vec();
    for response in [redirect, html, oversized] {
        let (address, _) = serve(vec![response]);
        let uri = format!("http://127.0.0.1:{}/snapshot", address.port());
        let target = CameraMediaConnectionTarget::new("127.0.0.1", address);
        let entity_id = EntityId::trusted("camera.one");
        assert!(fixture_executor()
            .fetch_snapshot_parts(&entity_id, &uri, Some(&target), 8)
            .is_err());
    }
}

#[test]
fn rejects_unpinned_plaintext_and_stream_execution_before_io() {
    let entity_id = EntityId::trusted("camera.one");
    let target =
        CameraMediaConnectionTarget::new("camera.local", "127.0.0.1:9".parse().unwrap());
    assert_eq!(
        CameraMediaHttpExecutor::default().fetch_snapshot_parts(
            &entity_id,
            "http://camera.local/snapshot",
            Some(&target),
            64,
        ),
        Err(CameraMediaExecutionError::Rejected)
    );
    assert_eq!(
        CameraMediaExecutor::close_stream(&mut fixture_executor(), &mut ()),
        Err(CameraMediaExecutionError::Rejected)
    );
}

#[test]
fn chunked_decoder_is_bounded_and_rejects_smuggling_shapes() {
    assert_eq!(
        decode_chunked(b"4\r\nRIFF\r\n0\r\n\r\n", 4).unwrap(),
        b"RIFF"
    );
    assert_eq!(
        decode_chunked(b"5\r\nlarge\r\n0\r\n\r\n", 4),
        Err(CameraMediaExecutionError::ResourceLimit)
    );
    assert!(decode_response(
        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        1024,
        1024,
    )
    .is_err());
}
