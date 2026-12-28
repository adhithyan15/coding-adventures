//! A host-only receiver with interchangeable stream, GATT and packet providers.

use std::io::{self, Read};
use std::num::NonZeroUsize;

use board_vm_bluetooth::{
    BleGattEndpoint, BoardBleGattTransport, BOARD_VM_BLE_NOTIFY_CHARACTERISTIC_UUID,
    BOARD_VM_BLE_SERVICE_UUID, BOARD_VM_BLE_WRITE_CHARACTERISTIC_UUID,
};
use board_vm_client::{BoardVmClient, RawFrameTransport, TransportError, UploadReport};
use board_vm_device::{BoardVmDevice, DeviceDescriptor};
use board_vm_loopback::FakeHal;
use board_vm_qualification_lab::FakeBoard;

type PicoDevice = BoardVmDevice<'static, FakeHal, 512, 16, 8>;

struct PacketLink {
    device: PicoDevice,
    packet_size: NonZeroUsize,
}

impl PacketLink {
    fn transfer(&self, raw: &[u8], out: &mut [u8]) -> Result<usize, TransportError> {
        // This fixture's link prefixes a length and splits the resulting record.
        // The device handler gets the reassembled logical frame only.
        let len = u16::try_from(raw.len()).map_err(|_| TransportError::ResponseTooLarge)?;
        let mut record = len.to_le_bytes().to_vec();
        record.extend_from_slice(raw);
        let mut received = Vec::with_capacity(record.len());
        for packet in record.chunks(self.packet_size.get()) {
            received.extend_from_slice(packet);
        }
        let declared = usize::from(u16::from_le_bytes([received[0], received[1]]));
        let body = &received[2..];
        if body.len() != declared {
            return Err(TransportError::Io);
        }
        out.get_mut(..declared)
            .ok_or(TransportError::ResponseTooLarge)?
            .copy_from_slice(body);
        Ok(declared)
    }
}

impl RawFrameTransport for PacketLink {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let mut received = [0; 512];
        let len = self.transfer(request, &mut received)?;
        let mut response = [0; 512];
        let len = self
            .device
            .handle_raw_frame(&received[..len], &mut [0; 503], &mut response)
            .map_err(|_| TransportError::Io)?;
        self.transfer(&response[..len], response_out)
    }
}

fn receive<T: RawFrameTransport>(link: T, program_id: u16, module: &[u8]) -> (UploadReport, T) {
    let mut client = BoardVmClient::<_, 512, 512, 512>::new(link);
    assert_eq!(client.hello(1).expect("HELLO").board_name, "pico");
    let report = client.upload_program(program_id, module).expect("upload");
    (report, client.into_transport())
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [_, framing, program_id] = args.as_slice() else {
        panic!("usage: fake_receive <stream|gatt|packet> <program-id>");
    };
    let program_id = program_id.parse().expect("program ID");
    let mut module = Vec::new();
    io::stdin()
        .take(497)
        .read_to_end(&mut module)
        .expect("read module");
    assert!(module.len() <= 496);
    let descriptor = DeviceDescriptor {
        max_frame_payload: 503,
        ..DeviceDescriptor::blink_mvp("pico", 1)
    };
    let report = match framing.as_str() {
        "stream" => {
            let link = FakeBoard::<_, 512, 16, 8>::new(descriptor, FakeHal::new(), 64);
            let (report, link) = receive(link, program_id, &module);
            assert_eq!(link.device.loaded_program_id(), Some(program_id));
            assert!(link.device.hal().events().is_empty());
            report
        }
        "gatt" => {
            let gatt = BleGattEndpoint {
                endpoint: "ble://lab-fixture".into(),
                device: "lab-fixture".into(),
                service_uuid: BOARD_VM_BLE_SERVICE_UUID.into(),
                write_characteristic_uuid: BOARD_VM_BLE_WRITE_CHARACTERISTIC_UUID.into(),
                notify_characteristic_uuid: BOARD_VM_BLE_NOTIFY_CHARACTERISTIC_UUID.into(),
            };
            let link = FakeBoard::<_, 512, 16, 8>::new(descriptor, FakeHal::new(), 11);
            let (report, transport) = receive(
                BoardBleGattTransport::<_, 1024>::new(gatt, link),
                program_id,
                &module,
            );
            let link = transport.into_inner();
            assert_eq!(link.device.loaded_program_id(), Some(program_id));
            assert!(link.device.hal().events().is_empty());
            report
        }
        "packet" => {
            let link = PacketLink {
                device: BoardVmDevice::new(descriptor, FakeHal::new()),
                packet_size: NonZeroUsize::new(11).unwrap(),
            };
            let (report, link) = receive(link, program_id, &module);
            assert_eq!(link.device.loaded_program_id(), Some(program_id));
            assert!(link.device.hal().events().is_empty());
            report
        }
        _ => panic!("unknown fixture wire mapping"),
    };
    println!(
        "{} {} {:08x}",
        report.program_id, report.total_len, report.program_crc32
    );
}
