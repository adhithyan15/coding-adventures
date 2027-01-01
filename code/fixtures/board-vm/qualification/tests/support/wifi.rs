use std::cell::Cell;
use std::rc::Rc;

use board_vm_client::{BoardVmClient, ClientError, RunReportInfo, RunValue};
use board_vm_device::{
    table_lists_exactly, DeviceDescriptor, BLINK_MVP_CAPABILITIES, ERROR_INVALID_PROGRAM,
};
use board_vm_host::{
    write_module, write_network_dns_resolve_module, write_network_wifi_associate_module,
    write_network_wifi_disconnect_module, write_network_wifi_status_module, ModuleSpec,
    NetworkDnsResolveProgram, NetworkWifiAssociateProgram, NetworkWifiDisconnectProgram,
    NetworkWifiStatusProgram,
};
use board_vm_ir::features::{call_feature, CALL_FEATURES};
use board_vm_ir::{
    Feature, FeatureSet, CAP_NETWORK_DNS_QUERY, CAP_NETWORK_DNS_RESOLVE,
    CAP_NETWORK_DNS_RESPONSE_IPV4, CAP_NETWORK_DNS_SET_SERVER, CAP_NETWORK_WIFI_ASSOCIATE,
    CAP_NETWORK_WIFI_DISCONNECT, CAP_NETWORK_WIFI_STATUS,
};
use board_vm_loopback::FakeHal;
use board_vm_protocol::{
    encode_caps_report, CapabilityDescriptor, CapsReportHeader, RunStatus,
    CAP_FLAG_BYTECODE_CALLABLE,
};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

use super::fake_hal::{FakeHal as SharedFake, HalModel, FROM_MODEL};
use super::{FakeBoard, PROGRAM_ID};

const LAB_SSID: &[u8] = b"model-ap";
const LAB_KEY: &[u8] = b"fixture-key-only";
const LAB_SERVICE: &[u8] = b"sensor.test";
const LAB_ADDRESS: u32 = u32::from_be_bytes([192, 0, 2, 7]);
const ASSOCIATE_MS: u32 = 20;
const ADDRESS_MS: u32 = 40;
const DEADLINE_MS: u32 = 100;

const fn capability(id: u16, name: &'static str) -> CapabilityDescriptor<'static> {
    CapabilityDescriptor {
        id,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name,
    }
}

const STATION_CAPS: [CapabilityDescriptor<'static>; 11] = [
    BLINK_MVP_CAPABILITIES[0],
    BLINK_MVP_CAPABILITIES[1],
    BLINK_MVP_CAPABILITIES[2],
    BLINK_MVP_CAPABILITIES[3],
    BLINK_MVP_CAPABILITIES[4],
    BLINK_MVP_CAPABILITIES[5],
    BLINK_MVP_CAPABILITIES[6],
    capability(CAP_NETWORK_WIFI_ASSOCIATE, "network.wifi.associate"),
    capability(CAP_NETWORK_WIFI_DISCONNECT, "network.wifi.disconnect"),
    capability(CAP_NETWORK_WIFI_STATUS, "network.wifi.status"),
    capability(CAP_NETWORK_DNS_RESOLVE, "network.dns.resolve"),
];

// BVM03 leaves the v1 status byte backend-defined. These numbers are fixtures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Status {
    Offline = 0,
    Associating = 1,
    WaitingForAddress = 2,
    Ready = 3,
    Rejected = 4,
    TimedOut = 5,
    Lost = 6,
}

enum StationState {
    Down(Status),
    Attempt { started: u32, outcome: JoinOutcome },
    Online,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinOutcome {
    Success,
    NoAccessPoint,
    BadCredentials,
    NoAddress,
}

struct Radio {
    now: Cell<u32>,
    visible: Cell<bool>,
    dhcp: Cell<bool>,
    attempts: Cell<u32>,
}

impl Radio {
    fn new() -> Self {
        Self {
            now: Cell::new(0),
            visible: Cell::new(true),
            dhcp: Cell::new(true),
            attempts: Cell::new(0),
        }
    }

    fn advance(&self, delta: u32) {
        self.now.set(self.now.get().wrapping_add(delta));
    }
}

type FakeStation<const BITS: u64 = FROM_MODEL> = SharedFake<FakeStationModel, BITS>;
const WITHOUT_RADIO: u64 = <FakeHal as BoardHal>::FEATURES.bits();

struct FakeStationModel {
    gpio: FakeHal,
    radio: Rc<Radio>,
    state: StationState,
    present: bool,
}

impl FakeStationModel {
    fn check_interface(&self, interface: u16) -> Result<(), HalError> {
        if !self.present {
            return Err(HalError::UnsupportedMode);
        }
        if interface != 0 {
            return Err(HalError::InvalidPin);
        }
        Ok(())
    }

    fn poll_status(&mut self) -> Status {
        match self.state {
            StationState::Down(status) => status,
            StationState::Online if self.radio.visible.get() => Status::Ready,
            StationState::Online => {
                self.state = StationState::Down(Status::Lost);
                Status::Lost
            }
            StationState::Attempt { started, outcome } => {
                let elapsed = self.now_ms().wrapping_sub(started);
                if elapsed >= ASSOCIATE_MS && outcome == JoinOutcome::BadCredentials {
                    self.state = StationState::Down(Status::Rejected);
                    return Status::Rejected;
                }
                if elapsed >= ADDRESS_MS && outcome == JoinOutcome::Success {
                    if !self.radio.visible.get() {
                        self.state = StationState::Down(Status::Lost);
                        return Status::Lost;
                    }
                    self.state = StationState::Online;
                    return Status::Ready;
                }
                if elapsed >= DEADLINE_MS {
                    self.state = StationState::Down(Status::TimedOut);
                    return Status::TimedOut;
                }
                if outcome == JoinOutcome::NoAccessPoint || elapsed < ASSOCIATE_MS {
                    return Status::Associating;
                }
                Status::WaitingForAddress
            }
        }
    }
}

impl HalModel for FakeStationModel {
    /// A station with a radio. A board without one is the same model under
    /// [`WITHOUT_RADIO`].
    const FEATURES: FeatureSet = <FakeHal as BoardHal>::FEATURES
        .with(Feature::Wifi)
        .with(Feature::Dns);

    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        self.gpio.gpio_open(pin, mode)
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.gpio.gpio_write(token, level)
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        self.gpio.gpio_read(token)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.gpio.gpio_close(token)
    }
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.radio.advance(u32::from(duration_ms));
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        self.radio.now.get()
    }
    fn network_wifi_associate(
        &mut self,
        interface: u16,
        ssid: &[u8],
        passphrase: &[u8],
    ) -> Result<u8, HalError> {
        self.check_interface(interface)?;
        self.radio.attempts.set(self.radio.attempts.get() + 1);
        // Capture a deterministic join script. The synthetic input bytes are never retained here.
        let outcome = if ssid != LAB_SSID || !self.radio.visible.get() {
            JoinOutcome::NoAccessPoint
        } else if passphrase != LAB_KEY {
            JoinOutcome::BadCredentials
        } else if !self.radio.dhcp.get() {
            JoinOutcome::NoAddress
        } else {
            JoinOutcome::Success
        };
        self.state = StationState::Attempt {
            started: self.now_ms(),
            outcome,
        };
        Ok(Status::Associating as u8)
    }
    fn network_wifi_status(&mut self, interface: u16) -> Result<u8, HalError> {
        self.check_interface(interface)?;
        Ok(self.poll_status() as u8)
    }
    fn network_wifi_disconnect(&mut self, interface: u16) -> Result<(), HalError> {
        self.check_interface(interface)?;
        self.state = StationState::Down(Status::Offline);
        Ok(())
    }
    fn network_dns_resolve(&mut self, interface: u16, hostname: &[u8]) -> Result<u32, HalError> {
        self.check_interface(interface)?;
        if self.poll_status() != Status::Ready || hostname != LAB_SERVICE {
            return Err(HalError::BoardFault);
        }
        Ok(LAB_ADDRESS)
    }
}

type WifiClient<const BITS: u64> =
    BoardVmClient<FakeBoard<FakeStation<BITS>, 256, 8, 2>, 512, 768, 768>;

struct Fixture<const BITS: u64 = FROM_MODEL> {
    radio: Rc<Radio>,
    client: WifiClient<BITS>,
}

impl<const BITS: u64> Fixture<BITS> {
    fn new() -> Self {
        let present = BITS != WITHOUT_RADIO;
        let radio = Rc::new(Radio::new());
        let station = FakeStation::<BITS>::of_set(FakeStationModel {
            radio: Rc::clone(&radio),
            gpio: FakeHal::new(),
            state: StationState::Down(Status::Offline),
            present,
        });
        let mut descriptor = DeviceDescriptor::blink_mvp("fake-wifi-station", 1);
        if present {
            descriptor.capabilities = &STATION_CAPS;
        }
        let mut client = BoardVmClient::new(FakeBoard::new(descriptor, station, 11));
        client.hello_with_name("wifi-qualification", 9).unwrap();
        let caps = client.query_caps().unwrap();
        for id in [
            CAP_NETWORK_WIFI_ASSOCIATE,
            CAP_NETWORK_WIFI_STATUS,
            CAP_NETWORK_WIFI_DISCONNECT,
            CAP_NETWORK_DNS_RESOLVE,
        ] {
            assert_eq!(caps.capabilities.iter().any(|cap| cap.id == id), present);
        }
        Self { radio, client }
    }

    fn run(&mut self, module: &[u8]) -> Result<RunReportInfo, ClientError> {
        self.client.upload_program(PROGRAM_ID, module)?;
        let report = self.client.run(PROGRAM_ID, 0, 32, 0)?;
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 0);
        Ok(report)
    }

    fn associate(
        &mut self,
        ssid: &[u8],
        passphrase: &[u8],
        interface: u8,
    ) -> Result<RunReportInfo, ClientError> {
        let mut module = [0; 128];
        let length = write_network_wifi_associate_module(
            NetworkWifiAssociateProgram {
                interface,
                ssid,
                passphrase,
                max_stack: 3,
            },
            &mut module,
        )
        .unwrap();
        self.run(&module[..length])
    }

    fn expect_status(&mut self, status: Status) {
        let mut module = [0; 128];
        let length = write_network_wifi_status_module(
            NetworkWifiStatusProgram {
                interface: 0,
                max_stack: 1,
            },
            &mut module,
        )
        .unwrap();
        let report = self.run(&module[..length]).unwrap();
        assert_eq!(
            report.returns,
            [RunValue::U8(status as u8)],
            "expected {status:?}"
        );
    }

    fn resolve(&mut self) -> Result<RunReportInfo, ClientError> {
        let mut module = [0; 128];
        let length = write_network_dns_resolve_module(
            NetworkDnsResolveProgram {
                interface: 0,
                hostname: LAB_SERVICE,
                max_stack: 2,
            },
            &mut module,
        )
        .unwrap();
        self.run(&module[..length])
    }
}

/// The `dns` bit admits every `dns` call, so a call this station does not
/// implement gets past admission and is refused by the HAL when it is made:
/// the run faults and the radio is left alone.
#[test]
fn a_dns_call_the_station_lacks_faults_without_touching_the_radio() {
    let mut f = <Fixture>::new();
    // push_u16 interface 0, push_u32 8.8.8.8, call dns.set_server, halt.
    let code = [
        0x13,
        0x00,
        0x00,
        0x14,
        0x08,
        0x08,
        0x08,
        0x08,
        0x40,
        CAP_NETWORK_DNS_SET_SERVER as u8,
        0x00,
    ];
    let mut module = [0; 64];
    let length = write_module(ModuleSpec::new(0, 2, &code), &mut module).unwrap();

    let error = f.run(&module[..length]).unwrap_err();

    // Not an admission refusal (that is 0x0201): the run reached the call,
    // eight bytes in, and the HAL's refusal ended it.
    assert!(
        matches!(&error, ClientError::Board(error)
            if error.code == ERROR_INVALID_PROGRAM && error.bytecode_offset == 8),
        "{error:?}"
    );
    assert_eq!(f.radio.attempts.get(), 0);
    f.expect_status(Status::Offline);
}

#[test]
fn link_readiness_gates_dns_and_survives_vm_stop() {
    let mut f = <Fixture>::new();
    f.expect_status(Status::Offline);
    let joining = f.associate(LAB_SSID, LAB_KEY, 0).unwrap();
    assert_eq!(joining.returns, [RunValue::U8(Status::Associating as u8)]);
    f.radio.advance(ASSOCIATE_MS);
    f.expect_status(Status::WaitingForAddress);
    assert!(matches!(f.resolve(), Err(ClientError::Board(_))));
    f.radio.advance(ADDRESS_MS - ASSOCIATE_MS);
    f.expect_status(Status::Ready);
    assert_eq!(f.resolve().unwrap().returns, [RunValue::U32(LAB_ADDRESS)]);
    assert_eq!(f.client.stop().unwrap().open_handles, 0);
    f.expect_status(Status::Ready);

    let mut module = [0; 128];
    let length = write_network_wifi_disconnect_module(
        NetworkWifiDisconnectProgram {
            interface: 0,
            max_stack: 1,
        },
        &mut module,
    )
    .unwrap();
    f.run(&module[..length]).unwrap();
    f.expect_status(Status::Offline);
    assert!(matches!(f.resolve(), Err(ClientError::Board(_))));
}

#[test]
fn rejects_credentials_and_recovers_after_ap_loss() {
    let mut f = <Fixture>::new();
    f.associate(LAB_SSID, b"wrong-fixture-key", 0).unwrap();
    f.radio.advance(ASSOCIATE_MS);
    f.expect_status(Status::Rejected);
    f.associate(LAB_SSID, LAB_KEY, 0).unwrap();
    f.radio.advance(ADDRESS_MS);
    f.expect_status(Status::Ready);

    f.radio.visible.set(false);
    f.expect_status(Status::Lost);
    assert!(matches!(f.resolve(), Err(ClientError::Board(_))));
    f.radio.visible.set(true);
    f.associate(LAB_SSID, LAB_KEY, 0).unwrap();
    f.radio.advance(ADDRESS_MS);
    assert_eq!(f.resolve().unwrap().returns, [RunValue::U32(LAB_ADDRESS)]);
    assert_eq!(f.radio.attempts.get(), 3);
}

#[test]
fn missing_ap_and_dhcp_time_out_even_across_virtual_clock_wrap() {
    let mut f = <Fixture>::new();
    f.radio.now.set(u32::MAX - 10);
    f.radio.visible.set(false);
    f.associate(LAB_SSID, LAB_KEY, 0).unwrap();
    f.radio.advance(ADDRESS_MS);
    f.expect_status(Status::Associating);
    f.radio.advance(DEADLINE_MS - ADDRESS_MS);
    f.expect_status(Status::TimedOut);

    f.radio.visible.set(true);
    f.radio.dhcp.set(false);
    f.associate(LAB_SSID, LAB_KEY, 0).unwrap();
    f.radio.advance(ADDRESS_MS);
    f.expect_status(Status::WaitingForAddress);
    f.radio.advance(DEADLINE_MS - ADDRESS_MS);
    f.expect_status(Status::TimedOut);
}

#[test]
fn successful_join_can_be_observed_after_the_attempt_deadline() {
    let mut f = <Fixture>::new();
    f.associate(LAB_SSID, LAB_KEY, 0).unwrap();
    f.radio.advance(DEADLINE_MS + 10);
    f.expect_status(Status::Ready);
}

#[test]
fn rejects_unadvertised_wifi_and_invalid_interfaces_before_join() {
    let mut absent = Fixture::<WITHOUT_RADIO>::new();
    let error = absent.associate(LAB_SSID, LAB_KEY, 0).unwrap_err();
    assert!(matches!(error, ClientError::Board(error) if error.code == 0x0201));
    assert_eq!(absent.radio.attempts.get(), 0);

    let mut present = <Fixture>::new();
    assert!(matches!(
        present.associate(LAB_SSID, LAB_KEY, 1),
        Err(ClientError::Board(_))
    ));
    assert_eq!(present.radio.attempts.get(), 0);
    present.expect_status(Status::Offline);
}

/// The table a station with a radio sends offers no call it does not run.
/// It leaves out three calls that the `dns` bit covers, because this model
/// does not implement them: a bit stands for every call of its feature, and
/// the station refuses these when they are made. Step 3.2 computes the
/// set from the traits a backend implements, so a partial feature will not be
/// expressible.
#[test]
fn the_station_table_offers_no_call_the_station_does_not_run() {
    let features = <FakeStation as BoardHal>::FEATURES;
    let unlisted: Vec<u16> = CALL_FEATURES
        .iter()
        .map(|call| call.id)
        .filter(|&id| features.runs_call(id))
        .filter(|&id| !STATION_CAPS.iter().any(|entry| entry.id == id))
        .collect();
    assert_eq!(
        unlisted,
        [
            CAP_NETWORK_DNS_SET_SERVER,
            CAP_NETWORK_DNS_QUERY,
            CAP_NETWORK_DNS_RESPONSE_IPV4
        ]
    );
    assert!(unlisted
        .iter()
        .all(|&id| call_feature(id) == Some(Feature::Dns)));
    assert!(STATION_CAPS
        .iter()
        .filter(|entry| entry.flags & CAP_FLAG_BYTECODE_CALLABLE != 0)
        .all(|entry| features.runs_call(entry.id)));
}

/// Without the radio, the table is exactly the station's calls.
#[test]
fn a_station_without_a_radio_lists_exactly_its_calls() {
    assert!(table_lists_exactly(
        &BLINK_MVP_CAPABILITIES,
        <FakeStation<WITHOUT_RADIO> as BoardHal>::FEATURES
    ));
}

#[test]
fn wifi_caps_response_needs_room_above_248_bytes() {
    let header = CapsReportHeader {
        board_id: "fake-wifi-station",
        runtime_id: board_vm_device::DEFAULT_DEVICE_RUNTIME_ID,
        max_program_bytes: 256,
        max_stack_values: 8,
        max_handles: 2,
        supports_store_program: false,
        capability_count: STATION_CAPS.len() as u32,
    };
    let mut response = [0; 503];
    let len = encode_caps_report(&header, &STATION_CAPS, &mut response).unwrap();
    assert!(
        len > 248,
        "the historical response buffer should be too small for this fixture"
    );
    println!(
        "Wi-Fi CAPS payload: {len} bytes, {} descriptors",
        STATION_CAPS.len()
    );
}
