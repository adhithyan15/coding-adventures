//! Explicit native device with both binary32 kernels and wrapping I32 Add.

use crate::{
    AddDriver, DriverError, F32AddDriver, F32AddPlan, F32MulPlan, FenceState, I32AddPlan, Kernel,
    MulDriver,
};

use super::{DeviceInfo, DeviceSelection, KernelSet, NativeCommand, NativeDevice, VulkanEntry};

/// Three fixed kernels sharing one in-process queue and one command slot.
pub struct NativeF32AddDevice(pub(super) NativeDevice);

impl NativeF32AddDevice {
    /// Compile all three fixed kernels on the explicitly selected device.
    ///
    /// # Safety
    ///
    /// The caller must provide an entry loaded from a trusted conforming
    /// Vulkan implementation. Its ownership transfers to this object.
    pub unsafe fn from_entry(
        entry: VulkanEntry,
        selection: DeviceSelection,
    ) -> Result<Self, DriverError> {
        Ok(Self(unsafe {
            NativeDevice::initialize(entry, selection, KernelSet::WithF32AddAndMul)?
        }))
    }

    pub fn device_info(&self) -> &DeviceInfo {
        self.0.device_info()
    }
}

impl AddDriver for NativeF32AddDevice {
    type Command = NativeCommand;

    fn prepare(
        &mut self,
        plan: I32AddPlan,
        inputs: [&[u8]; 2],
    ) -> Result<NativeCommand, DriverError> {
        self.0.prepare(plan, inputs)
    }

    fn submit(&mut self, command: &mut NativeCommand) -> Result<(), DriverError> {
        self.0.submit(command)
    }

    fn wait(
        &mut self,
        command: &mut NativeCommand,
        timeout_ns: u64,
    ) -> Result<FenceState, DriverError> {
        self.0.wait(command, timeout_ns)
    }

    fn readback(
        &mut self,
        command: &mut NativeCommand,
        output: &mut [u8],
    ) -> Result<usize, DriverError> {
        self.0.readback(command, output)
    }
}

impl MulDriver for NativeF32AddDevice {
    fn prepare_mul(
        &mut self,
        plan: F32MulPlan,
        inputs: [&[u8]; 2],
    ) -> Result<NativeCommand, DriverError> {
        self.0.prepare_kernel(Kernel::F32Mul, plan.layout, inputs)
    }
}

impl F32AddDriver for NativeF32AddDevice {
    fn prepare_f32_add(
        &mut self,
        plan: F32AddPlan,
        inputs: [&[u8]; 2],
    ) -> Result<NativeCommand, DriverError> {
        self.0.prepare_kernel(Kernel::F32Add, plan.layout, inputs)
    }
}
