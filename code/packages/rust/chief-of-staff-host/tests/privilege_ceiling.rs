//! D18V V-D2a (#22147): a Level 1 host that no supervisor admitted still
//! refuses a package whose manifest claims more than its signing key allows.
//!
//! The test plays the orchestrator itself: it completes the real secure
//! bootstrap and sends real trust and launch-binding records, but performs no
//! admission check of its own. The streams are in-memory queues, so the host's
//! own entry point runs unchanged.

use chief_of_staff_host::{run_level_one_host, HostError};
use chief_of_staff_host_control_protocol::{
    ChannelBinding, ChannelBindingAccess, LaunchBindings, LevelOneModelBinding,
    OrchestratorControl, PackageTrust, PackageTrustType,
};
use chief_of_staff_host_runtime::{
    verify_agent_package, HostRuntimeError, PackageKeyType, PackageKeyring, TrustedPackageKey,
};
use chief_of_staff_secure_host_channel::{ClientHello, HostId, OrchestratorBootstrap, SessionId};
use chief_of_staff_skill_package::build_signed_skill_package;
use chief_of_staff_skill_runtime::LevelOneRuntimeError;
use chief_of_staff_tool_api::PrivilegeTier;
use coding_adventures_ed25519::generate_keypair;
use coding_adventures_x3dh::generate_identity_keypair;
use std::io::{self, Read, Write};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const KEY_ID: &str = "developer-ceiling-test";
const SKILL: &str = "---\nagent: weather-reporter\ndescription: Reports a forecast for a requested city.\nprivilege_tier: 3\nreads: [weather-requests]\nwrites: [weather-reports]\nmessage_schema_versions: [weather-requests=1, weather-reports=1]\n---\n# Weather Reporter\n\nReport a brief forecast for the requested city.\n\n## Capabilities needed\n- none\n\n## Tools needed\n- none\n\n## Tool capabilities needed\n- none\n";

/// The host's end of the pipe it reads.
struct QueueReader(Receiver<Vec<u8>>, Vec<u8>);

impl Read for QueueReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.1.is_empty() {
            // A closed queue is end of file.
            self.1 = self.0.recv().unwrap_or_default();
        }
        let count = buffer.len().min(self.1.len());
        buffer[..count].copy_from_slice(&self.1[..count]);
        self.1.drain(..count);
        Ok(count)
    }
}

/// The host's end of the pipe it writes.
struct QueueWriter(Sender<Vec<u8>>);

impl Write for QueueWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .send(bytes.to_vec())
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Frame one record as the supervisor does: a big-endian length, then bytes.
fn send(sender: &Sender<Vec<u8>>, record: &[u8]) {
    let mut framed = u32::try_from(record.len()).unwrap().to_be_bytes().to_vec();
    framed.extend_from_slice(record);
    sender.send(framed).unwrap();
}

fn uuid_v7(last: u8) -> [u8; 16] {
    let mut bytes = [0; 16];
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    bytes[15] = last;
    bytes
}

#[test]
fn a_host_outside_the_supervisor_refuses_a_tier_above_the_keys_ceiling() {
    let path = std::env::temp_dir().join(format!(
        "chief-host-ceiling-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let (public_key, secret_key) = generate_keypair(&[91; 32]);
    build_signed_skill_package(&path, SKILL, KEY_ID, &secret_key).unwrap();
    let mut keyring = PackageKeyring::new();
    keyring
        .trust(
            TrustedPackageKey::new(
                KEY_ID,
                PackageKeyType::Developer,
                public_key,
                PrivilegeTier::Tier1,
            )
            .unwrap(),
        )
        .unwrap();
    // The signature is good: only the claimed tier is at fault.
    let digest = verify_agent_package(&path, &keyring).unwrap().digest();

    let (to_host, host_input) = channel::<Vec<u8>>();
    let (host_output, from_host) = channel::<Vec<u8>>();
    let package_path = path.clone();
    let host = thread::spawn(move || {
        run_level_one_host(
            QueueReader(host_input, Vec::new()),
            QueueWriter(host_output),
            &package_path,
        )
    });

    let mut incoming = QueueReader(from_host, Vec::new());
    let mut receive = move || -> Option<Vec<u8>> {
        let mut length = [0; 4];
        incoming.read_exact(&mut length).ok()?;
        let mut record = vec![0; u32::from_be_bytes(length) as usize];
        incoming.read_exact(&mut record).ok()?;
        Some(record)
    };

    let identity = generate_identity_keypair();
    let bootstrap = OrchestratorBootstrap::new(
        &identity,
        HostId::new("ceiling-host".to_owned()).unwrap(),
        SessionId::new(uuid_v7(9)).unwrap(),
    )
    .unwrap();
    send(&to_host, bootstrap.offer().unwrap().as_bytes());
    let hello = ClientHello::from_bytes(&receive().unwrap()).unwrap();
    let mut control = OrchestratorControl::new(bootstrap.accept(&hello).unwrap(), digest).unwrap();
    let trust = PackageTrust::new(KEY_ID, PackageTrustType::Developer, public_key, 1).unwrap();
    send(&to_host, &control.provide_package_trust(trust).unwrap());
    let bindings = LaunchBindings::new(
        vec![
            ChannelBinding::new("weather-requests", ChannelBindingAccess::Read, uuid_v7(1))
                .unwrap(),
            ChannelBinding::new("weather-reports", ChannelBindingAccess::Write, uuid_v7(2))
                .unwrap(),
        ],
        Some(LevelOneModelBinding::new("test-model", 0.0, 128).unwrap()),
    )
    .unwrap();
    send(
        &to_host,
        &control.provide_launch_bindings(bindings).unwrap(),
    );

    // An admitted host says Ready next; a refusing one just closes its end.
    let ready = receive();
    // End of input, so that a host which wrongly carried on also finishes.
    drop(to_host);
    let result = host.join().unwrap();
    std::fs::remove_dir_all(path).unwrap();

    assert!(ready.is_none(), "the host must not report ready");
    assert!(
        matches!(
            &result,
            Err(HostError::Runtime(error))
                if matches!(
                    error.as_ref(),
                    LevelOneRuntimeError::Admission(cause)
                        if matches!(**cause, HostRuntimeError::PackageTierExceeded { .. })
                )
        ),
        "unexpected result: {result:?}"
    );
}
