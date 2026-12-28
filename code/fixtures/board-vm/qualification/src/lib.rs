//! Host-only transport doubles for exercising the production device endpoint.

use std::collections::VecDeque;

use board_vm_bluetooth::{
    BleGattIo, BluetoothTransportError, BOARD_VM_BLE_NOTIFY_CHARACTERISTIC_UUID,
    BOARD_VM_BLE_WRITE_CHARACTERISTIC_UUID,
};
use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_device::{BoardVmDevice, DeviceByteStream, DeviceDescriptor, DeviceStreamEndpoint};
use board_vm_protocol::{
    decode_frame, decode_wire_frame, encode_frame, encode_wire_frame, Frame, MessageType,
};
use board_vm_runtime::BoardHal;

#[derive(Default)]
struct MemoryWire {
    inbound: VecDeque<u8>,
    outbound: Vec<u8>,
}

impl DeviceByteStream for MemoryWire {
    type Error = ();

    fn read_byte(&mut self) -> Result<u8, Self::Error> {
        self.inbound.pop_front().ok_or(())
    }

    fn try_read_byte(&mut self) -> Result<Option<u8>, Self::Error> {
        Ok(self.inbound.pop_front())
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.outbound.extend_from_slice(bytes);
        Ok(())
    }
}

pub struct FakeBoard<H: BoardHal, const PROGRAM: usize, const STACK: usize, const HANDLES: usize> {
    pub device: BoardVmDevice<'static, H, PROGRAM, STACK, HANDLES>,
    // Match the deployed Uno endpoint's capacity for larger CAPS replies.
    endpoint: DeviceStreamEndpoint<MemoryWire, 1024, 512, 503>,
    window: usize,
    pub fault: Option<(MessageType, LinkFault)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkFault {
    DisconnectBeforeDispatch,
    DropReply,
    TruncateReply,
    CorruptReply,
    WrongRequestId,
}

impl<H: BoardHal, const PROGRAM: usize, const STACK: usize, const HANDLES: usize>
    FakeBoard<H, PROGRAM, STACK, HANDLES>
{
    pub fn new(descriptor: DeviceDescriptor<'static>, hal: H, window: usize) -> Self {
        Self::from_device(BoardVmDevice::new(descriptor, hal), window)
    }

    /// Preserve the descriptor and limits chosen by a real board adapter.
    pub fn from_device(
        device: BoardVmDevice<'static, H, PROGRAM, STACK, HANDLES>,
        window: usize,
    ) -> Self {
        assert!(window > 0);
        Self {
            device,
            endpoint: DeviceStreamEndpoint::new(MemoryWire::default()),
            window,
            fault: None,
        }
    }
}

impl<H: BoardHal, const PROGRAM: usize, const STACK: usize, const HANDLES: usize> BleGattIo
    for FakeBoard<H, PROGRAM, STACK, HANDLES>
{
    fn write_characteristic(
        &mut self,
        uuid: &str,
        bytes: &[u8],
    ) -> Result<(), BluetoothTransportError> {
        if uuid != BOARD_VM_BLE_WRITE_CHARACTERISTIC_UUID {
            return Err(BluetoothTransportError::Link);
        }
        for chunk in bytes.chunks(self.window) {
            self.endpoint.inner_mut().inbound.extend(chunk);
            self.endpoint
                .serve_available(&mut self.device)
                .map_err(|_| BluetoothTransportError::Link)?;
        }
        Ok(())
    }

    fn read_notification(
        &mut self,
        uuid: &str,
        out: &mut [u8],
    ) -> Result<usize, BluetoothTransportError> {
        if uuid != BOARD_VM_BLE_NOTIFY_CHARACTERISTIC_UUID {
            return Err(BluetoothTransportError::Link);
        }
        let pending = &mut self.endpoint.inner_mut().outbound;
        let n = pending.len().min(self.window).min(out.len());
        out[..n].copy_from_slice(&pending[..n]);
        pending.drain(..n);
        Ok(n)
    }
}

impl<H: BoardHal, const PROGRAM: usize, const STACK: usize, const HANDLES: usize> RawFrameTransport
    for FakeBoard<H, PROGRAM, STACK, HANDLES>
{
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let fault = self.fault.and_then(|(message, fault)| {
            decode_frame(request)
                .ok()
                .filter(|frame| frame.message_type == message)
                .map(|_| fault)
        });
        if fault.is_some() {
            self.fault = None;
        }
        if fault == Some(LinkFault::DisconnectBeforeDispatch) {
            return Err(TransportError::Io);
        }
        let mut wire = [0; 1024];
        let len = encode_wire_frame(request, &mut wire).map_err(|_| TransportError::Io)?;
        for chunk in wire[..len].chunks(self.window) {
            self.endpoint.inner_mut().inbound.extend(chunk);
            self.endpoint
                .serve_available(&mut self.device)
                .map_err(|_| TransportError::Io)?;
        }
        let mut response = std::mem::take(&mut self.endpoint.inner_mut().outbound);
        if fault == Some(LinkFault::DropReply) {
            return Err(TransportError::Io);
        }
        if fault == Some(LinkFault::TruncateReply) {
            response.pop();
        }

        // Packets on the reply path have the same synthetic bound.
        let mut collected = [0; 1024];
        let mut received = 0;
        for chunk in response.chunks(self.window) {
            let end = received + chunk.len();
            collected
                .get_mut(received..end)
                .ok_or(TransportError::ResponseTooLarge)?
                .copy_from_slice(chunk);
            received = end;
        }
        let len = decode_wire_frame(&collected[..received], response_out)
            .map_err(|_| TransportError::Io)?;
        match fault {
            Some(LinkFault::CorruptReply) if len > 0 => response_out[len - 1] ^= 1,
            Some(LinkFault::WrongRequestId) => {
                let reply = decode_frame(&response_out[..len]).map_err(|_| TransportError::Io)?;
                let wrong = Frame {
                    request_id: reply.request_id.wrapping_add(1),
                    ..reply
                };
                let len = encode_frame(&wrong, &mut collected).map_err(|_| TransportError::Io)?;
                response_out
                    .get_mut(..len)
                    .ok_or(TransportError::ResponseTooLarge)?
                    .copy_from_slice(&collected[..len]);
                return Ok(len);
            }
            _ => {}
        }
        Ok(len)
    }
}
