use super::*;
use smart_home_camera_media::{
    CameraMediaAccessRequest, CameraMediaClock, CameraMediaError, CameraMediaExecution,
    CameraMediaExecutionError, CameraMediaExecutionResult, CameraMediaExecutor,
    CameraMediaNonceError, CameraMediaNonceSource, CameraMediaPolicy,
    CameraMediaPrincipalSource, CameraMediaService,
};
use smart_home_core::{AgentId, CapabilityGrant, CapabilityGrantId, PrivilegeTier};
use std::cell::Cell;
use std::io::{BufRead, BufReader};
use std::net::{TcpListener, UdpSocket};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;

const USERNAME: &str = "operator";
const PASSWORD: &str = "fixture-password";

struct FixedNonce([u8; 16]);

impl CameraMediaNonceSource for FixedNonce {
    fn fill_nonce(&mut self, output: &mut [u8; 16]) -> Result<(), CameraMediaNonceError> {
        output.copy_from_slice(&self.0);
        Ok(())
    }
}

#[derive(Clone)]
struct TestClock(Rc<Cell<u64>>);

impl CameraMediaClock for TestClock {
    fn now_ms(&self) -> u64 {
        self.0.get()
    }
}

struct FixedPrincipal(AgentId);

impl CameraMediaPrincipalSource for FixedPrincipal {
    fn current_principal(&self) -> Option<AgentId> {
        Some(self.0.clone())
    }
}

struct SnapshotDeliveryHost {
    saw_snapshot_endpoint: Rc<Cell<bool>>,
    saw_pinned_target: Rc<Cell<bool>>,
    expected_address: SocketAddr,
}

impl CameraMediaExecutor for SnapshotDeliveryHost {
    type Stream = ();

    fn deliver(
        &mut self,
        execution: CameraMediaExecution<'_>,
    ) -> Result<CameraMediaExecutionResult<Self::Stream>, CameraMediaExecutionError> {
        self.saw_snapshot_endpoint
            .set(execution.endpoint_uri().contains("snapshot.jpg"));
        self.saw_pinned_target
            .set(execution.connection_target().is_some_and(|target| {
                target.canonical_host() == "127.0.0.1"
                    && target.pinned_address() == self.expected_address
            }));
        Ok(CameraMediaExecutionResult::snapshot(vec![0x5a; 128]))
    }

    fn close_stream(
        &mut self,
        _stream: &mut Self::Stream,
    ) -> Result<(), CameraMediaExecutionError> {
        Ok(())
    }
}

fn soap(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><s:Envelope xmlns:s="{SOAP_NAMESPACE}" xmlns:tds="{DEVICE_NAMESPACE}" xmlns:trt="{MEDIA_NAMESPACE}" xmlns:tt="{SCHEMA_NAMESPACE}"><s:Body>{body}</s:Body></s:Envelope>"#
    )
}

#[test]
fn ws_discovery_probe_match_becomes_d23_record() {
    let sender: SocketAddr = "10.0.0.10:3702".parse().unwrap();
    let message_id = "urn:uuid:fixture-probe";
    let response = format!(
        r#"<s:Envelope xmlns:s="{SOAP_NAMESPACE}" xmlns:a="{WSA_NAMESPACE}" xmlns:d="{WSD_NAMESPACE}"><s:Header><a:RelatesTo>{message_id}</a:RelatesTo></s:Header><s:Body><d:ProbeMatches><d:ProbeMatch><a:EndpointReference><a:Address>urn:uuid:camera-1</a:Address></a:EndpointReference><d:Types>dn:NetworkVideoTransmitter</d:Types><d:Scopes>onvif://www.onvif.org/name/Front%20Door</d:Scopes><d:XAddrs>https://10.0.0.10/onvif/device_service</d:XAddrs><d:MetadataVersion>4</d:MetadataVersion></d:ProbeMatch></d:ProbeMatches></s:Body></s:Envelope>"#
    );
    let matched = parse_probe_matches(&response, sender, message_id, false).unwrap();
    let report = OnvifDiscoveryReport {
        matches: matched,
        failures: Vec::new(),
    };
    let records = report.discovery_records(100).unwrap();
    assert_eq!(records[0].source, DiscoverySource::WsDiscovery);
    assert_eq!(records[0].protocol_family, ProtocolFamily::Onvif);
    assert_eq!(records[0].display_name.as_deref(), Some("Front Door"));
    assert_eq!(records[0].confidence, DiscoveryConfidence::Candidate);
    assert_eq!(
        records[0].pairing_requirement,
        PairingRequirement::Credentials
    );
}

#[test]
fn conflicting_duplicate_endpoint_references_fail_closed() {
    let source: SocketAddr = "10.0.0.8:3702".parse().unwrap();
    let mut report = OnvifDiscoveryReport::default();
    let mut seen = BTreeMap::new();
    let mut conflicted = BTreeSet::new();
    let first = OnvifDiscoveryMatch {
        endpoint_reference: "urn:uuid:camera".to_string(),
        types: vec!["dn:NetworkVideoTransmitter".to_string()],
        scopes: vec!["onvif://www.onvif.org/name/Front".to_string()],
        xaddrs: vec!["https://10.0.0.8/onvif/device_service".to_string()],
        metadata_version: Some(1),
        source,
    };
    merge_discovery_match(&mut report, &mut seen, &mut conflicted, first.clone());
    merge_discovery_match(&mut report, &mut seen, &mut conflicted, first.clone());
    let mut conflicting = first.clone();
    conflicting.xaddrs = vec!["https://10.0.0.9/onvif/device_service".to_string()];
    merge_discovery_match(&mut report, &mut seen, &mut conflicted, conflicting);
    merge_discovery_match(&mut report, &mut seen, &mut conflicted, first);
    assert!(report.matches.is_empty());
    assert!(seen.is_empty());
    assert!(conflicted.contains("urn:uuid:camera"));
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].message, "endpoint_reference_conflict");
}

#[test]
fn real_udp_scan_sends_probe_and_collects_response() {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let destination = socket.local_addr().unwrap();
    let server = thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        let (size, peer) = socket.recv_from(&mut buffer).unwrap();
        let probe = std::str::from_utf8(&buffer[..size]).unwrap();
        assert!(probe.contains("NetworkVideoTransmitter"));
        let message_id = probe
            .split("<a:MessageID>")
            .nth(1)
            .unwrap()
            .split("</a:MessageID>")
            .next()
            .unwrap();
        let response = format!(
            r#"<s:Envelope xmlns:s="{SOAP_NAMESPACE}" xmlns:a="{WSA_NAMESPACE}" xmlns:d="{WSD_NAMESPACE}"><s:Header><a:RelatesTo>{message_id}</a:RelatesTo></s:Header><s:Body><d:ProbeMatches><d:ProbeMatch><a:EndpointReference><a:Address>urn:uuid:loopback-camera</a:Address></a:EndpointReference><d:Types>dn:NetworkVideoTransmitter</d:Types><d:Scopes>onvif://www.onvif.org/name/Loopback</d:Scopes><d:XAddrs>http://127.0.0.1/onvif/device_service</d:XAddrs><d:MetadataVersion>1</d:MetadataVersion></d:ProbeMatch></d:ProbeMatches></s:Body></s:Envelope>"#
        );
        socket.send_to(response.as_bytes(), peer).unwrap();
    });
    let report =
        scan_ws_discovery_with_policy(destination, Duration::from_secs(2), 1, true).unwrap();
    server.join().unwrap();
    assert_eq!(report.matches.len(), 1);
    assert!(report.failures.is_empty());
}

#[test]
fn ws_security_uses_password_digest_without_exposing_password() {
    let credentials = OnvifCredentials::new(USERNAME, PASSWORD).unwrap();
    let envelope = build_authenticated_envelope(
        "http://camera/onvif/device_service",
        GET_DEVICE_INFORMATION_ACTION,
        "<tds:GetDeviceInformation/>",
        &credentials,
        b"fixture-nonce",
        "2026-08-01T00:00:00.000Z",
    )
    .unwrap();
    assert!(envelope.contains(USERNAME));
    assert!(envelope.contains("PasswordDigest"));
    assert!(!envelope.contains(PASSWORD));
    assert!(!format!("{credentials:?}").contains(PASSWORD));
}

#[test]
fn origin_policy_rejects_unreviewed_components_and_keeps_secure_resources_pinned() {
    let private_ip: IpAddr = "10.0.0.8".parse().unwrap();
    let policy = OnvifOriginPolicy::review(
        "https://camera.lan:8443/onvif/device_service",
        &[private_ip],
        false,
    )
    .unwrap();
    assert_eq!(
        policy
            .approve_soap("https://camera.lan:8443/onvif/media_service")
            .unwrap()
            .pinned_address(),
        SocketAddr::new(private_ip, 8443)
    );
    assert_eq!(
        policy
            .approve_resource("rtsps://camera.lan:8443/live")
            .unwrap()
            .pinned_address(),
        SocketAddr::new(private_ip, 8443)
    );
    for endpoint in [
        "https://camera.lan:9443/onvif/media_service",
        "https://other.lan:8443/onvif/media_service",
        "https://bad_host:8443/onvif/media_service",
        "https://camera.lan:8443/onvif/media_service\r\nInjected: yes",
    ] {
        assert!(policy.approve_soap(endpoint).is_err(), "{endpoint}");
    }
    assert_eq!(
        OnvifOriginPolicy::review(
            "https://camera.lan/onvif/device_service",
            &["10.0.0.8".parse().unwrap(), "10.0.0.9".parse().unwrap()],
            false,
        )
        .unwrap_err()
        .origin_policy_code(),
        Some("dns_rebinding")
    );
    assert_eq!(
        OnvifOriginPolicy::review(
            "https://camera.example/onvif/device_service",
            &["203.0.113.9".parse().unwrap()],
            false,
        )
        .unwrap_err()
        .origin_policy_code(),
        Some("unsafe_address")
    );
}

#[test]
fn bracketed_ipv6_origin_normalizes_at_the_tls_boundary() {
    let loopback = IpAddr::V6(std::net::Ipv6Addr::LOCALHOST);
    let policy =
        OnvifOriginPolicy::review("https://[::1]/onvif/device_service", &[loopback], false)
            .unwrap();
    let approved = policy.approved_endpoint();
    assert_eq!(approved.canonical_host(), "[::1]");
    assert_eq!(approved.pinned_address(), SocketAddr::new(loopback, 443));

    let tls_endpoint = tls_platform::TlsEndpoint::new(
        approved.canonical_host(),
        approved.pinned_address().port(),
    )
    .unwrap();
    assert_eq!(tls_endpoint.server_name(), "::1");
}

#[test]
fn origin_and_tls_debug_text_redact_device_controlled_details() {
    let policy = OnvifOriginPolicy::review(
        "https://camera.lan/onvif/device_service",
        &["10.0.0.8".parse().unwrap()],
        false,
    )
    .unwrap();
    let endpoint = policy.approved_endpoint().clone();
    for debug in [format!("{policy:?}"), format!("{endpoint:?}")] {
        assert!(!debug.contains("super-secret"));
        assert!(!debug.contains("camera.lan"));
        assert!(!debug.contains("10.0.0.8"));
    }
    let error = OnvifOriginPolicy::review(
        "https://camera.lan/onvif/device_service?token=super-secret",
        &["10.0.0.8".parse().unwrap()],
        false,
    )
    .unwrap_err();
    assert_eq!(error.origin_policy_code(), Some("query_forbidden"));
    assert!(!error.to_string().contains("super-secret"));
    let media_endpoint = OnvifMediaEndpoint::from_approved(
        policy
            .approve_resource("rtsps://camera.lan:443/live?token=media-secret")
            .unwrap(),
    );
    assert!(!format!("{media_endpoint:?}").contains("media-secret"));
    let error = map_tls_error(TlsError::Backend {
        code: 99,
        message: "certificate for super-secret.camera.lan".to_string(),
    });
    assert_eq!(error, OnvifError::Tls("backend_failed".to_string()));
    assert!(!error.to_string().contains("super-secret"));
}

struct OversizeTransport;

impl OnvifSoapTransport for OversizeTransport {
    fn post_soap(
        &mut self,
        _endpoint: &ApprovedOnvifEndpoint,
        _action: &str,
        _envelope: &[u8],
    ) -> Result<Vec<u8>, OnvifError> {
        Ok(vec![b'x'; 9])
    }
}

#[test]
fn client_enforces_response_ceiling_for_custom_transports() {
    let policy = OnvifOriginPolicy::review(
        "https://10.0.0.8/onvif/device_service",
        &["10.0.0.8".parse().unwrap()],
        false,
    )
    .unwrap();
    let endpoint = policy.approved_endpoint().clone();
    let credentials = OnvifCredentials::new(USERNAME, PASSWORD).unwrap();
    let mut client = OnvifClient::new(OversizeTransport, policy).with_max_response_bytes(8);
    assert_eq!(
        client
            .call(&endpoint, "fixture-action", "<fixture/>", &credentials)
            .unwrap_err(),
        OnvifError::ResponseTooLarge { limit: 8 }
    );
}

#[test]
fn hostile_response_bounds_and_faults_are_redacted() {
    let profiles = (0..=MAX_ONVIF_PROFILES)
        .map(|index| format!("<trt:Profiles token=\"p{index}\"/>"))
        .collect::<String>();
    let document = parse_xml(&soap(&format!(
        "<trt:GetProfilesResponse>{profiles}</trt:GetProfilesResponse>"
    )))
    .unwrap();
    assert_eq!(
        parse_profiles(&document.root)
            .unwrap_err()
            .origin_policy_code(),
        Some("size_limit")
    );

    let fault = parse_xml(&soap(
        "<s:Fault><s:Reason><s:Text>attacker-controlled-secret</s:Text></s:Reason></s:Fault>",
    ))
    .unwrap();
    let error = soap_fault(&fault.root).unwrap_err();
    assert_eq!(error, OnvifError::SoapFault);
    assert!(!error.to_string().contains("attacker-controlled-secret"));

    let redirect =
        b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.2/\r\nContent-Length: 0\r\n\r\n";
    assert_eq!(
        decode_http_response(redirect, 1024)
            .unwrap_err()
            .origin_policy_code(),
        Some("redirect_forbidden")
    );
}

#[test]
fn real_http_camera_inspection_projects_runtime_and_private_media_leases() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let base = format!("http://{address}");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server_requests = Arc::clone(&requests);
    let server_base = base.clone();
    let server = thread::spawn(move || {
        for _ in 0..5 {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut headers = String::new();
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_length = value.trim().parse().unwrap();
                }
                headers.push_str(&line);
            }
            let mut body = vec![0u8; content_length];
            reader.read_exact(&mut body).unwrap();
            let body = String::from_utf8(body).unwrap();
            server_requests.lock().unwrap().push(body.clone());
            let response_body = if body.contains("GetDeviceInformation") {
                soap("<tds:GetDeviceInformationResponse><tds:Manufacturer>Acme</tds:Manufacturer><tds:Model>DoorCam</tds:Model><tds:FirmwareVersion>1.2.3</tds:FirmwareVersion><tds:SerialNumber>CAM-001</tds:SerialNumber><tds:HardwareId>HW-9</tds:HardwareId></tds:GetDeviceInformationResponse>")
            } else if body.contains("GetCapabilities") {
                soap(&format!("<tds:GetCapabilitiesResponse><tds:Capabilities><tt:Media><tt:XAddr>{server_base}/onvif/media_service</tt:XAddr></tt:Media></tds:Capabilities></tds:GetCapabilitiesResponse>"))
            } else if body.contains("GetProfiles") {
                soap("<trt:GetProfilesResponse><trt:Profiles token=\"profile-main\"><tt:Name>Main Stream</tt:Name><tt:VideoEncoderConfiguration><tt:Encoding>H264</tt:Encoding><tt:Resolution><tt:Width>1920</tt:Width><tt:Height>1080</tt:Height></tt:Resolution><tt:RateControl><tt:FrameRateLimit>30</tt:FrameRateLimit></tt:RateControl></tt:VideoEncoderConfiguration></trt:Profiles></trt:GetProfilesResponse>")
            } else if body.contains("GetSnapshotUri") {
                soap(&format!("<trt:GetSnapshotUriResponse><trt:MediaUri><tt:Uri>{server_base}/snapshot.jpg</tt:Uri></trt:MediaUri></trt:GetSnapshotUriResponse>"))
            } else {
                soap(&format!("<trt:GetStreamUriResponse><trt:MediaUri><tt:Uri>rtsp://{address}/private-stream</tt:Uri></trt:MediaUri></trt:GetStreamUriResponse>"))
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/soap+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            );
            reader.get_mut().write_all(response.as_bytes()).unwrap();
        }
    });

    let credentials = OnvifCredentials::new(USERNAME, PASSWORD).unwrap();
    let policy = OnvifOriginPolicy::review(
        &format!("{base}/onvif/device_service"),
        &[address.ip()],
        true,
    )
    .unwrap();
    let mut client = OnvifClient::new(
        OnvifLanTransport::default().with_timeout(Duration::from_secs(2)),
        policy,
    );
    let snapshot = client
        .inspect_camera(&format!("{base}/onvif/device_service"), &credentials)
        .unwrap();
    server.join().unwrap();
    assert_eq!(snapshot.device_information.model, "DoorCam");
    assert_eq!(snapshot.profiles.len(), 1);
    assert_eq!(snapshot.profiles[0].width, Some(1920));
    assert!(snapshot.profiles[0].has_snapshot_uri());
    assert!(snapshot.profiles[0].has_stream_uri());

    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 5);
    assert!(captured
        .iter()
        .all(|request| request.contains("PasswordDigest")));
    assert!(captured.iter().all(|request| !request.contains(PASSWORD)));
    drop(captured);

    let mut runtime = SmartHomeRuntime::default();
    let principal = AgentId::trusted("dashboard-user");
    let clock_value = Rc::new(Cell::new(1_000));
    let saw_snapshot_endpoint = Rc::new(Cell::new(false));
    let saw_pinned_target = Rc::new(Cell::new(false));
    let mut media = CameraMediaService::new(
        CameraMediaPolicy {
            allow_plaintext_loopback: true,
            ..CameraMediaPolicy::default()
        },
        TestClock(Rc::clone(&clock_value)),
        FixedNonce([0x44; 16]),
        FixedPrincipal(principal.clone()),
        SnapshotDeliveryHost {
            saw_snapshot_endpoint: Rc::clone(&saw_snapshot_endpoint),
            saw_pinned_target: Rc::clone(&saw_pinned_target),
            expected_address: address,
        },
    );
    let installed = install_camera_snapshot(
        &mut runtime,
        &mut media,
        &OnvifCameraConfig {
            bridge_id: BridgeId::trusted("onvif-loopback"),
            endpoint_reference: "urn:uuid:loopback-camera".to_string(),
            credential_ref: VaultRef::trusted("vault:onvif:camera-1"),
        },
        &snapshot,
        1_000,
    )
    .unwrap();
    assert_eq!(installed.entity_ids.len(), 1);
    assert_eq!(installed.snapshot_endpoint_count, 1);
    assert_eq!(installed.stream_endpoint_count, 1);
    assert_eq!(runtime.registry().devices().count(), 1);
    assert_eq!(runtime.registry().entities().count(), 1);
    assert_eq!(
        runtime
            .registry()
            .entity(&installed.entity_ids[0])
            .unwrap()
            .kind,
        EntityKind::Camera
    );

    runtime
        .registry_mut()
        .upsert_capability_grant(CapabilityGrant::for_entity_capability(
            CapabilityGrantId::trusted("camera-preview"),
            principal.clone(),
            installed.entity_ids[0].clone(),
            CapabilityId::trusted(SNAPSHOT_CAPABILITY_ID),
            PrivilegeTier::HumanApproval,
            "operator",
            1_000,
        ));
    clock_value.set(1_001);
    let lease = media
        .issue_lease(
            &runtime,
            CameraMediaAccessRequest::new(
                installed.entity_ids[0].clone(),
                CameraMediaKind::Snapshot,
                "door preview",
                5_000,
            ),
        )
        .unwrap();
    clock_value.set(1_002);
    let delivery = media.deliver_lease(&runtime, &lease.lease_id).unwrap();
    assert_eq!(delivery.snapshot_bytes().unwrap().len(), 128);
    assert!(saw_snapshot_endpoint.get());
    assert!(saw_pinned_target.get());
    assert!(!format!("{:?}", runtime.durable_snapshot()).contains("snapshot.jpg"));
    assert!(
        !format!("{:?}", media.audit_records().collect::<Vec<_>>()).contains("private-stream")
    );
    clock_value.set(1_003);
    assert!(matches!(
        media.deliver_lease(&runtime, &lease.lease_id),
        Err(CameraMediaError::UnknownLease)
    ));
}
