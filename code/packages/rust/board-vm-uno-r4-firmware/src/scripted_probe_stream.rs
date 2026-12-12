use board_vm_device::DeviceByteStream;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeStreamError {
    BufferTooSmall,
    EndOfInput,
}

pub struct ProbeStream<const READ_BYTES: usize, const WRITE_BYTES: usize> {
    read: [u8; READ_BYTES],
    read_len: usize,
    read_offset: usize,
    written: [u8; WRITE_BYTES],
    written_len: usize,
}

impl<const READ_BYTES: usize, const WRITE_BYTES: usize> ProbeStream<READ_BYTES, WRITE_BYTES> {
    pub fn with_read(bytes: &[u8]) -> Result<Self, ProbeStreamError> {
        if bytes.len() > READ_BYTES {
            return Err(ProbeStreamError::BufferTooSmall);
        }
        let mut read = [0; READ_BYTES];
        read[..bytes.len()].copy_from_slice(bytes);
        Ok(Self {
            read,
            read_len: bytes.len(),
            read_offset: 0,
            written: [0; WRITE_BYTES],
            written_len: 0,
        })
    }

    pub fn written(&self) -> &[u8] {
        &self.written[..self.written_len]
    }
}

impl<const READ_BYTES: usize, const WRITE_BYTES: usize> DeviceByteStream
    for ProbeStream<READ_BYTES, WRITE_BYTES>
{
    type Error = ProbeStreamError;

    fn read_byte(&mut self) -> Result<u8, Self::Error> {
        if self.read_offset >= self.read_len {
            return Err(ProbeStreamError::EndOfInput);
        }
        let byte = self.read[self.read_offset];
        self.read_offset += 1;
        Ok(byte)
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        let end = self
            .written_len
            .checked_add(bytes.len())
            .ok_or(ProbeStreamError::BufferTooSmall)?;
        if end > WRITE_BYTES {
            return Err(ProbeStreamError::BufferTooSmall);
        }
        self.written[self.written_len..end].copy_from_slice(bytes);
        self.written_len = end;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{ProbeStream, ProbeStreamError};
    use board_vm_device::DeviceByteStream;

    #[test]
    fn bounded_read_owns_input_and_reports_end_of_input_stably() {
        let mut input = [0x12, 0x34];
        let mut stream = ProbeStream::<2, 0>::with_read(&input).unwrap();
        input[0] = 0xff;

        assert_eq!(input[0], 0xff);
        assert_eq!(stream.read_byte(), Ok(0x12));
        assert_eq!(stream.read_byte(), Ok(0x34));
        assert_eq!(stream.read_byte(), Err(ProbeStreamError::EndOfInput));
        assert_eq!(stream.read_byte(), Err(ProbeStreamError::EndOfInput));
    }

    #[test]
    fn bounded_read_rejects_input_that_exceeds_its_fixed_array() {
        assert!(matches!(
            ProbeStream::<1, 0>::with_read(&[0x12, 0x34]),
            Err(ProbeStreamError::BufferTooSmall)
        ));
    }

    #[test]
    fn bounded_writes_append_and_reject_overflow_without_partial_append() {
        let mut stream = ProbeStream::<0, 3>::with_read(&[]).unwrap();
        assert_eq!(stream.write_all(&[0x10, 0x20]), Ok(()));
        assert_eq!(stream.write_all(&[0x30]), Ok(()));
        assert_eq!(stream.written(), &[0x10, 0x20, 0x30]);

        assert_eq!(
            stream.write_all(&[0x40]),
            Err(ProbeStreamError::BufferTooSmall)
        );
        assert_eq!(stream.written(), &[0x10, 0x20, 0x30]);
    }
}
