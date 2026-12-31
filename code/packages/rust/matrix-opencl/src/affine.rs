//! Explicit, private-buffer binary32 affine execution.

use std::fmt;

use crate::{AddDevice, DeviceError, OpenClExecutor, MAX_BUFFER};

/// Borrowed flat vectors for one binary32 multiply followed by addition.
#[derive(Clone, Copy, Debug)]
pub struct ResidentAffinePlan<'a> {
    inputs: [&'a [u8]; 3],
    bytes: usize,
}

impl<'a> ResidentAffinePlan<'a> {
    /// Bind equal-sized little-endian F32 vectors in input, scale, bias order.
    pub fn new(
        input: &'a [u8],
        scale: &'a [u8],
        bias: &'a [u8],
    ) -> Result<Self, ResidentAffineError> {
        let bytes = input.len();
        if scale.len() != bytes || bias.len() != bytes {
            return Err(ResidentAffineError::LengthMismatch);
        }
        if !bytes.is_multiple_of(4) {
            return Err(ResidentAffineError::InvalidExtent);
        }
        if bytes > MAX_BUFFER {
            return Err(ResidentAffineError::ResourceLimit);
        }
        Ok(Self {
            inputs: [input, scale, bias],
            bytes,
        })
    }

    pub fn elements(&self) -> usize {
        self.bytes / 4
    }
}

/// A device command failure and any releases whose outcomes are unconfirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffineDeviceError {
    pub command: Option<DeviceError>,
    /// Failed releases in the order they were attempted.
    pub cleanup: Vec<DeviceError>,
}

impl From<DeviceError> for AffineDeviceError {
    fn from(error: DeviceError) -> Self {
        Self {
            command: Some(error),
            cleanup: Vec::new(),
        }
    }
}

impl fmt::Display for AffineDeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "affine command {:?}, unconfirmed releases {:?}",
            self.command, self.cleanup
        )
    }
}

impl std::error::Error for AffineDeviceError {}

/// An explicitly capable device with a non-fused binary32 affine kernel.
/// Successful commands complete before returning. The kernel reads three
/// inputs, writes only its separate output, and rounds the product before
/// adding the bias.
pub trait AffineDevice: AddDevice {
    fn allocate_affine_buffer(&mut self, bytes: usize) -> Result<Self::Buffer, AffineDeviceError> {
        self.allocate(bytes).map_err(Into::into)
    }

    fn upload_affine_buffer(
        &mut self,
        buffer: &Self::Buffer,
        data: &[u8],
    ) -> Result<(), AffineDeviceError> {
        self.upload(buffer, 0, data).map_err(Into::into)
    }

    fn download_affine_buffer(
        &mut self,
        buffer: &Self::Buffer,
        data: &mut [u8],
    ) -> Result<(), AffineDeviceError> {
        self.download(buffer, 0, data).map_err(Into::into)
    }

    fn affine(
        &mut self,
        input: &Self::Buffer,
        scale: &Self::Buffer,
        bias: &Self::Buffer,
        output: &Self::Buffer,
        elements: usize,
    ) -> Result<(), AffineDeviceError>;

    /// Attempt one release. An unconfirmed release must not be retried by Drop.
    fn release_affine_buffer(&mut self, buffer: Self::Buffer) -> Result<(), DeviceError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResidentAffineError {
    LengthMismatch,
    InvalidExtent,
    ResourceLimit,
    Unavailable(&'static str),
    Execution(AffineDeviceError),
}

impl fmt::Display for ResidentAffineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LengthMismatch => f.write_str("affine input, scale and bias lengths differ"),
            Self::InvalidExtent => f.write_str("affine vectors require whole binary32 words"),
            Self::ResourceLimit => f.write_str("resident affine resources exceed OpenCL limits"),
            Self::Unavailable(reason) => write!(f, "resident affine unavailable ({reason})"),
            Self::Execution(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ResidentAffineError {}

impl<D: AffineDevice> OpenClExecutor<D> {
    /// Upload, execute one device affine kernel, and read its final result.
    /// No temporary buffer is installed in the executor's public buffer table.
    pub fn run_resident_affine(
        &self,
        plan: &ResidentAffinePlan<'_>,
    ) -> Result<Vec<u8>, ResidentAffineError> {
        use ResidentAffineError::{Execution, ResourceLimit, Unavailable};

        let mut state = self
            .state
            .lock()
            .map_err(|_| Unavailable("executor lock poisoned"))?;
        if state.stopping || !state.affine_ready {
            return Err(Unavailable(
                "executor stopped or affine release unconfirmed",
            ));
        }
        if plan.bytes == 0 {
            return Ok(Vec::new());
        }
        let budget = plan.bytes.checked_mul(4).ok_or(ResourceLimit)?;
        if !state.fits_resident(budget, 4) {
            return Err(ResourceLimit);
        }

        let device = &mut state.device;
        let mut buffers = Vec::with_capacity(4);
        let result = (|| {
            for _ in 0..4 {
                buffers.push(device.allocate_affine_buffer(plan.bytes)?);
            }
            for (buffer, data) in buffers.iter().zip(plan.inputs) {
                device.upload_affine_buffer(buffer, data)?;
            }
            device.affine(
                &buffers[0],
                &buffers[1],
                &buffers[2],
                &buffers[3],
                plan.elements(),
            )?;
            let mut bytes = vec![0; plan.bytes];
            device.download_affine_buffer(&buffers[3], &mut bytes)?;
            Ok(bytes)
        })();
        let (output, mut failure) = match result {
            Ok(bytes) => (
                Some(bytes),
                AffineDeviceError {
                    command: None,
                    cleanup: Vec::new(),
                },
            ),
            Err(failure) => (None, failure),
        };
        for buffer in buffers.into_iter().rev() {
            if let Err(error) = device.release_affine_buffer(buffer) {
                failure.cleanup.push(error);
            }
        }
        state.affine_ready = failure.cleanup.is_empty();
        if let Some(bytes) = output.filter(|_| state.affine_ready) {
            return Ok(bytes);
        }
        Err(Execution(failure))
    }
}
