//! Explicit Vulkan 1.1 device setup for the fixed offscreen compute pipelines.

use std::{cell::Cell, ffi::CStr, rc::Rc};

use ash::vk;

pub use ash::Entry as VulkanEntry;

use crate::{
    AddDriver, BinaryLayout, DriverError, F32MulPlan, FenceState, I32AddPlan, Kernel, MulDriver,
    MAX_WORDS, WORD_BYTES, WORKGROUP_WORDS,
};

mod affine;
mod f32_add;
mod job;
mod storage;

use affine::AffineJob;
pub use f32_add::NativeF32AddDevice;
use job::{create_command, CommandResources};
use storage::Buffer;

const MAX_STORAGE_BYTES: u32 = MAX_WORDS * WORD_BYTES as u32;
const MAX_WORKGROUPS: u32 = MAX_WORDS.div_ceil(WORKGROUP_WORDS);

/// The application selects a physical device and queue family by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceSelection {
    pub device_index: usize,
    pub queue_family_index: u32,
    pub allow_cpu: bool,
}

/// Identity of the selected Vulkan device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    pub device_type: vk::PhysicalDeviceType,
    pub vendor_id: u32,
    pub device_id: u32,
    pub driver_version: u32,
}

struct Instance {
    // Entry owns the loader, which must outlive every function pointer.
    _entry: VulkanEntry,
    raw: ash::Instance,
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe { self.raw.destroy_instance(None) };
    }
}

struct Device {
    _instance: Instance,
    raw: ash::Device,
    queue: vk::Queue,
    family: u32,
    info: DeviceInfo,
    memory: vk::PhysicalDeviceMemoryProperties,
    storage_alignment: u64,
    descriptor_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    add_pipeline: vk::Pipeline,
    mul_pipeline: vk::Pipeline,
    f32_add_pipeline: vk::Pipeline,
    usable: Cell<bool>,
    active: Cell<bool>,
}

impl Drop for Device {
    fn drop(&mut self) {
        // Commands hold this device alive until their resources are released.
        unsafe {
            self.raw.destroy_pipeline(self.f32_add_pipeline, None);
            self.raw.destroy_pipeline(self.mul_pipeline, None);
            self.raw.destroy_pipeline(self.add_pipeline, None);
            self.raw.destroy_pipeline_layout(self.layout, None);
            self.raw
                .destroy_descriptor_set_layout(self.descriptor_layout, None);
            self.raw.destroy_device(None);
        }
    }
}

/// One native device with an in-process, thread-confined compute queue.
pub struct NativeDevice {
    device: Rc<Device>,
}

/// A selected device with fixed I32 Add and F32 Mul pipelines on one queue.
pub struct NativeMulDevice(NativeDevice);

#[derive(Clone, Copy)]
enum KernelSet {
    I32Add,
    WithF32Mul,
    WithF32AddAndMul,
}

impl NativeDevice {
    /// Create the compute pipeline on the caller's selected Vulkan device.
    ///
    /// # Safety
    ///
    /// The caller must provide an entry loaded from a trusted conforming
    /// Vulkan implementation. Its ownership transfers to this object.
    pub unsafe fn from_entry(
        entry: VulkanEntry,
        selection: DeviceSelection,
    ) -> Result<Self, DriverError> {
        unsafe { Self::initialize(entry, selection, KernelSet::I32Add) }
    }

    unsafe fn initialize(
        entry: VulkanEntry,
        selection: DeviceSelection,
        kernels: KernelSet,
    ) -> Result<Self, DriverError> {
        if !cfg!(target_endian = "little") {
            return Err(DriverError::Unavailable(
                "Vulkan I32 Add requires little-endian host storage",
            ));
        }
        let version = vk_call(
            "enumerate Vulkan version",
            entry.try_enumerate_instance_version(),
        )?;
        if version.is_none_or(|version| version < vk::API_VERSION_1_1) {
            return Err(DriverError::Unavailable("Vulkan 1.1 is required"));
        }
        let extensions = vk_call(
            "enumerate instance extensions",
            entry.enumerate_instance_extension_properties(None),
        )?;
        let portability = vk::KhrPortabilityEnumerationFn::name();
        let mut properties = vk::InstanceCreateInfo::builder();
        let names = [portability.as_ptr()];
        if has_extension(&extensions, portability) {
            properties = properties
                .enabled_extension_names(&names)
                .flags(vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR);
        }
        let app = vk::ApplicationInfo::builder()
            .application_name(c"matrix-vulkan")
            .api_version(vk::API_VERSION_1_1);
        let raw = vk_call("create Vulkan instance", unsafe {
            entry.create_instance(&properties.application_info(&app), None)
        })?;
        let instance = Instance { _entry: entry, raw };
        let devices = vk_call("enumerate physical devices", unsafe {
            instance.raw.enumerate_physical_devices()
        })?;
        let physical = *devices
            .get(selection.device_index)
            .ok_or(DriverError::Unavailable(
                "selected Vulkan device does not exist",
            ))?;
        let props = unsafe { instance.raw.get_physical_device_properties(physical) };
        let families = unsafe {
            instance
                .raw
                .get_physical_device_queue_family_properties(physical)
        };
        validate_selection(selection, &props, &families)?;
        let memory = unsafe { instance.raw.get_physical_device_memory_properties(physical) };
        let extensions = vk_call("enumerate device extensions", unsafe {
            instance.raw.enumerate_device_extension_properties(physical)
        })?;

        let subset = vk::KhrPortabilitySubsetFn::name();
        let names = [subset.as_ptr()];
        let priority = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::builder()
            .queue_family_index(selection.queue_family_index)
            .queue_priorities(&priority)
            .build()];
        let mut info = vk::DeviceCreateInfo::builder().queue_create_infos(&queues);
        if has_extension(&extensions, subset) {
            info = info.enabled_extension_names(&names);
        }
        let name_bytes: Vec<_> = props.device_name.iter().map(|&byte| byte as u8).collect();
        let name = CStr::from_bytes_until_nul(&name_bytes)
            .map_err(|_| DriverError::Unavailable("invalid Vulkan device name"))?
            .to_string_lossy()
            .into_owned();
        let raw = vk_call("create selected Vulkan device", unsafe {
            instance.raw.create_device(physical, &info, None)
        })?;
        let queue = unsafe { raw.get_device_queue(selection.queue_family_index, 0) };
        let mut device = Device {
            _instance: instance,
            raw,
            queue,
            family: selection.queue_family_index,
            info: DeviceInfo {
                name,
                device_type: props.device_type,
                vendor_id: props.vendor_id,
                device_id: props.device_id,
                driver_version: props.driver_version,
            },
            memory,
            storage_alignment: props.limits.min_storage_buffer_offset_alignment,
            descriptor_layout: vk::DescriptorSetLayout::null(),
            layout: vk::PipelineLayout::null(),
            add_pipeline: vk::Pipeline::null(),
            mul_pipeline: vk::Pipeline::null(),
            f32_add_pipeline: vk::Pipeline::null(),
            usable: Cell::new(true),
            active: Cell::new(false),
        };
        device.create_pipelines(kernels)?;
        Ok(Self {
            device: Rc::new(device),
        })
    }

    pub fn device_info(&self) -> &DeviceInfo {
        &self.device.info
    }

    fn prepare_kernel(
        &mut self,
        kernel: Kernel,
        layout: BinaryLayout,
        inputs: [&[u8]; 2],
    ) -> Result<NativeCommand, DriverError> {
        self.ensure_usable()?;
        layout.validate_inputs(inputs).map_err(|_| {
            DriverError::Unavailable(kernel.label(
                "Add input lengths differ from the plan",
                "Mul input lengths differ from the plan",
                "F32 Add input lengths differ from the plan",
            ))
        })?;
        let slot = CommandSlot::reserve(&self.device)?;
        let result = create_command(Rc::clone(&self.device), kernel, layout, inputs);
        if matches!(&result, Err(DriverError::DeviceLost)) {
            self.device.usable.set(false);
        }
        Ok(NativeCommand {
            resources: Some(NativeRecording::Single(result?)),
            state: CommandState::Prepared,
            _slot: slot,
        })
    }

    fn check_command(&self, command: &NativeCommand) -> Result<(), DriverError> {
        if !Rc::ptr_eq(&self.device, command.resources().handles().device) {
            return Err(DriverError::Unavailable(
                "command belongs to another Vulkan device",
            ));
        }
        self.ensure_usable()
    }

    fn ensure_usable(&self) -> Result<(), DriverError> {
        if self.device.usable.get() {
            Ok(())
        } else {
            Err(DriverError::DeviceLost)
        }
    }
}

fn has_extension(extensions: &[vk::ExtensionProperties], name: &CStr) -> bool {
    extensions.iter().any(|extension| {
        extension
            .extension_name
            .iter()
            .map(|&byte| byte as u8)
            .take(name.to_bytes_with_nul().len())
            .eq(name.to_bytes_with_nul().iter().copied())
    })
}

fn validate_selection(
    selection: DeviceSelection,
    props: &vk::PhysicalDeviceProperties,
    queues: &[vk::QueueFamilyProperties],
) -> Result<(), DriverError> {
    let queue =
        queues
            .get(selection.queue_family_index as usize)
            .ok_or(DriverError::Unavailable(
                "selected Vulkan queue does not exist",
            ))?;
    if queue.queue_count == 0 || !queue.queue_flags.contains(vk::QueueFlags::COMPUTE) {
        return Err(DriverError::Unavailable(
            "selected Vulkan queue does not run compute",
        ));
    }
    match props.device_type {
        vk::PhysicalDeviceType::DISCRETE_GPU
        | vk::PhysicalDeviceType::INTEGRATED_GPU
        | vk::PhysicalDeviceType::VIRTUAL_GPU => {}
        vk::PhysicalDeviceType::CPU if selection.allow_cpu => {}
        _ => {
            return Err(DriverError::Unavailable(
                "selected Vulkan device type is not enabled",
            ))
        }
    }
    let limits = &props.limits;
    if props.api_version < vk::API_VERSION_1_1
        || limits.max_compute_work_group_invocations < WORKGROUP_WORDS
        || limits.max_compute_work_group_size[0] < WORKGROUP_WORDS
        || limits.max_compute_work_group_count[0] < MAX_WORKGROUPS
        || limits.max_storage_buffer_range < MAX_STORAGE_BYTES
    {
        return Err(DriverError::Unavailable(
            "selected device lacks the Vulkan Add limits",
        ));
    }
    Ok(())
}

impl Device {
    fn pipeline(&self, kernel: Kernel) -> vk::Pipeline {
        match kernel {
            Kernel::I32Add => self.add_pipeline,
            Kernel::F32Mul => self.mul_pipeline,
            Kernel::F32Add => self.f32_add_pipeline,
        }
    }

    fn create_pipelines(&mut self, kernels: KernelSet) -> Result<(), DriverError> {
        let bindings = [0, 1, 2].map(|binding| {
            vk::DescriptorSetLayoutBinding::builder()
                .binding(binding)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE)
                .build()
        });
        self.descriptor_layout = vk_call("create Add descriptor layout", unsafe {
            self.raw.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::builder().bindings(&bindings),
                None,
            )
        })?;
        self.layout = vk_call("create Add pipeline layout", unsafe {
            self.raw.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::builder().set_layouts(&[self.descriptor_layout]),
                None,
            )
        })?;
        self.add_pipeline = self.create_pipeline(Kernel::I32Add)?;
        if matches!(kernels, KernelSet::WithF32Mul | KernelSet::WithF32AddAndMul) {
            self.mul_pipeline = self.create_pipeline(Kernel::F32Mul)?;
        }
        if matches!(kernels, KernelSet::WithF32AddAndMul) {
            self.f32_add_pipeline = self.create_pipeline(Kernel::F32Add)?;
        }
        Ok(())
    }

    fn create_pipeline(&self, kernel: Kernel) -> Result<vk::Pipeline, DriverError> {
        let words = compile_shader(kernel)?;
        let shader = vk_call(
            kernel.label(
                "create Add shader module",
                "create Mul shader module",
                "create F32 Add shader module",
            ),
            unsafe {
                self.raw
                    .create_shader_module(&vk::ShaderModuleCreateInfo::builder().code(&words), None)
            },
        )?;
        let stage = vk::PipelineShaderStageCreateInfo::builder()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(shader)
            .name(kernel.entry_point())
            .build();
        let pipeline = vk::ComputePipelineCreateInfo::builder()
            .stage(stage)
            .layout(self.layout)
            .build();
        let created = unsafe {
            self.raw
                .create_compute_pipelines(vk::PipelineCache::null(), &[pipeline], None)
        };
        unsafe { self.raw.destroy_shader_module(shader, None) };
        match created {
            Ok(pipelines) => Ok(pipelines[0]),
            Err((partial, error)) => {
                for pipeline in partial {
                    unsafe { self.raw.destroy_pipeline(pipeline, None) };
                }
                Err(driver_error(
                    kernel.label(
                        "create Add pipeline",
                        "create Mul pipeline",
                        "create F32 Add pipeline",
                    ),
                    error,
                ))
            }
        }
    }
}

impl Kernel {
    fn label(
        self,
        i32_add: &'static str,
        f32_mul: &'static str,
        f32_add: &'static str,
    ) -> &'static str {
        match self {
            Self::I32Add => i32_add,
            Self::F32Mul => f32_mul,
            Self::F32Add => f32_add,
        }
    }

    fn source(self) -> &'static str {
        match self {
            Self::I32Add => include_str!("add_i32.wgsl"),
            Self::F32Mul => include_str!("multiply_f32.wgsl"),
            Self::F32Add => include_str!("add_f32.wgsl"),
        }
    }

    fn entry_point(self) -> &'static CStr {
        match self {
            Self::I32Add => c"add_i32",
            Self::F32Mul => c"multiply_f32",
            Self::F32Add => c"add_f32",
        }
    }
}

fn compile_shader(kernel: Kernel) -> Result<Vec<u32>, DriverError> {
    let source = kernel.source();
    let module = naga::front::wgsl::parse_str(source).map_err(|_| {
        DriverError::Unavailable(kernel.label(
            "fixed Add WGSL parsing failed",
            "fixed Mul WGSL parsing failed",
            "fixed F32 Add WGSL parsing failed",
        ))
    })?;
    let validation = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|_| {
        DriverError::Unavailable(kernel.label(
            "fixed Add WGSL validation failed",
            "fixed Mul WGSL validation failed",
            "fixed F32 Add WGSL validation failed",
        ))
    })?;
    naga::back::spv::write_vec(
        &module,
        &validation,
        &naga::back::spv::Options::default(),
        Some(&naga::back::spv::PipelineOptions {
            shader_stage: naga::ShaderStage::Compute,
            entry_point: kernel
                .entry_point()
                .to_str()
                .expect("fixed entry point is ASCII")
                .into(),
        }),
    )
    .map_err(|_| {
        DriverError::Unavailable(kernel.label(
            "fixed Add SPIR-V emission failed",
            "fixed Mul SPIR-V emission failed",
            "fixed F32 Add SPIR-V emission failed",
        ))
    })
}

/// Owns the allocations referenced by one command buffer.
pub struct NativeCommand {
    resources: Option<NativeRecording>,
    state: CommandState,
    _slot: CommandSlot,
}

enum NativeRecording {
    Single(CommandResources),
    Affine(AffineJob),
}

struct CommandHandles<'a> {
    device: &'a Rc<Device>,
    command: vk::CommandBuffer,
    fence: vk::Fence,
}

impl NativeRecording {
    fn handles(&self) -> CommandHandles<'_> {
        match self {
            Self::Single(job) => CommandHandles {
                device: &job.device,
                command: job.command,
                fence: job.fence,
            },
            Self::Affine(job) => CommandHandles {
                device: &job.device,
                command: job.command,
                fence: job.fence,
            },
        }
    }

    fn label(
        &self,
        i32_add: &'static str,
        f32_mul: &'static str,
        f32_add: &'static str,
        affine: &'static str,
    ) -> &'static str {
        match self {
            Self::Single(job) => job.kernel.label(i32_add, f32_mul, f32_add),
            Self::Affine(_) => affine,
        }
    }

    fn readback(&mut self, output: &mut [u8]) -> Result<usize, DriverError> {
        match self {
            Self::Single(job) => job.output.read(output),
            Self::Affine(job) => job.readback(output),
        }
    }
}

struct CommandSlot(Rc<Device>);

impl CommandSlot {
    fn reserve(device: &Rc<Device>) -> Result<Self, DriverError> {
        if device.active.replace(true) {
            return Err(DriverError::Busy);
        }
        Ok(Self(Rc::clone(device)))
    }
}

impl Drop for CommandSlot {
    fn drop(&mut self) {
        self.0.active.set(false);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommandState {
    Prepared,
    Pending,
    Complete,
    Failed,
}

impl NativeCommand {
    fn resources(&self) -> &NativeRecording {
        self.resources
            .as_ref()
            .expect("a live command owns its resources")
    }

    fn resources_mut(&mut self) -> &mut NativeRecording {
        self.resources
            .as_mut()
            .expect("a live command owns its resources")
    }
}

impl Drop for NativeCommand {
    fn drop(&mut self) {
        let Some(resources) = self.resources.take() else {
            return;
        };
        if self.state == CommandState::Pending {
            // Device idle drains every submission even when an earlier wait
            // returned an indeterminate status or the caller stopped polling.
            let handles = resources.handles();
            match unsafe { handles.device.raw.device_wait_idle() } {
                Ok(()) => {}
                Err(vk::Result::ERROR_DEVICE_LOST) => handles.device.usable.set(false),
                Err(_) => {
                    handles.device.usable.set(false);
                    let fence = unsafe { handles.device.raw.get_fence_status(handles.fence) };
                    if !fence_confirms_release(fence) {
                        // Keep the possibly live resources and loader alive.
                        std::mem::forget(resources);
                    }
                }
            }
        }
    }
}

fn fence_confirms_release(status: Result<bool, vk::Result>) -> bool {
    // A lost device has terminal resource ownership even though its
    // contents cannot be read. See the Vulkan specification's Lost Device section.
    matches!(status, Ok(true) | Err(vk::Result::ERROR_DEVICE_LOST))
}

impl AddDriver for NativeDevice {
    type Command = NativeCommand;

    fn prepare(
        &mut self,
        plan: I32AddPlan,
        inputs: [&[u8]; 2],
    ) -> Result<NativeCommand, DriverError> {
        self.prepare_kernel(Kernel::I32Add, plan.layout(), inputs)
    }

    fn submit(&mut self, command: &mut NativeCommand) -> Result<(), DriverError> {
        self.check_command(command)?;
        if command.state != CommandState::Prepared {
            return Err(DriverError::Unavailable("command was already submitted"));
        }
        let result = {
            let handles = command.resources().handles();
            let commands = [handles.command];
            let submission = vk::SubmitInfo::builder().command_buffers(&commands).build();
            unsafe {
                self.device
                    .raw
                    .queue_submit(self.device.queue, &[submission], handles.fence)
            }
        };
        match result {
            Ok(()) => {
                command.state = CommandState::Pending;
                Ok(())
            }
            Err(vk::Result::ERROR_DEVICE_LOST) => {
                command.state = CommandState::Pending;
                self.device.usable.set(false);
                Err(DriverError::DeviceLost)
            }
            Err(error) => Err(driver_error(
                command.resources().label(
                    "submit Add",
                    "submit Mul",
                    "submit F32 Add",
                    "submit F32 affine",
                ),
                error,
            )),
        }
    }

    fn wait(
        &mut self,
        command: &mut NativeCommand,
        timeout_ns: u64,
    ) -> Result<FenceState, DriverError> {
        self.check_command(command)?;
        if command.state != CommandState::Pending {
            return Err(DriverError::Unavailable(
                "command has no submission to wait for",
            ));
        }
        let fence = command.resources().handles().fence;
        match unsafe { self.device.raw.wait_for_fences(&[fence], true, timeout_ns) } {
            Ok(()) => {
                command.state = CommandState::Complete;
                Ok(FenceState::Complete)
            }
            Err(vk::Result::TIMEOUT) => Ok(FenceState::Pending),
            Err(vk::Result::ERROR_DEVICE_LOST) => {
                // A device-lost wait is terminal for resource ownership,
                // but the contents of those allocations are invalid.
                command.state = CommandState::Failed;
                self.device.usable.set(false);
                Err(DriverError::DeviceLost)
            }
            Err(error) => Err(driver_error(
                command.resources().label(
                    "wait for Add",
                    "wait for Mul",
                    "wait for F32 Add",
                    "wait for F32 affine",
                ),
                error,
            )),
        }
    }

    fn readback(
        &mut self,
        command: &mut NativeCommand,
        output: &mut [u8],
    ) -> Result<usize, DriverError> {
        self.check_command(command)?;
        if command.state != CommandState::Complete {
            return Err(DriverError::Unavailable("command has no completed output"));
        }
        let readback = command.resources_mut().readback(output);
        if matches!(&readback, Err(DriverError::DeviceLost)) {
            self.device.usable.set(false);
        }
        readback
    }
}

impl NativeMulDevice {
    /// Compile both fixed kernels on the explicitly selected device.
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
            NativeDevice::initialize(entry, selection, KernelSet::WithF32Mul)?
        }))
    }

    pub fn device_info(&self) -> &DeviceInfo {
        self.0.device_info()
    }
}

impl AddDriver for NativeMulDevice {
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

impl MulDriver for NativeMulDevice {
    fn prepare_mul(
        &mut self,
        plan: F32MulPlan,
        inputs: [&[u8]; 2],
    ) -> Result<NativeCommand, DriverError> {
        self.0.prepare_kernel(Kernel::F32Mul, plan.layout, inputs)
    }
}

fn vk_call<T>(operation: &'static str, result: Result<T, vk::Result>) -> Result<T, DriverError> {
    result.map_err(|error| driver_error(operation, error))
}

fn driver_error(operation: &'static str, error: vk::Result) -> DriverError {
    if error == vk::Result::ERROR_DEVICE_LOST {
        DriverError::DeviceLost
    } else {
        DriverError::Call {
            operation,
            code: error.as_raw(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiply_shader_uses_only_core_u32_and_i32_arithmetic() {
        assert_integer_shader(Kernel::F32Mul, &[(32, 0), (32, 1)]);
    }

    #[test]
    fn binary32_add_shader_uses_only_core_u32_arithmetic() {
        assert_integer_shader(Kernel::F32Add, &[(32, 0)]);
    }

    fn assert_integer_shader(kernel: Kernel, types: &[(u32, u32)]) {
        const CAPABILITY: u32 = 17;
        const TYPE_INT: u32 = 21;
        const TYPE_FLOAT: u32 = 22;
        const SHADER: u32 = 1;

        let words = compile_shader(kernel).unwrap();
        assert_eq!(words[0], 0x07230203);
        let mut capabilities = Vec::new();
        let mut integer_types = Vec::new();
        let mut remaining = &words[5..];
        while let Some(&instruction) = remaining.first() {
            let len = (instruction >> 16) as usize;
            assert!((1..=remaining.len()).contains(&len));
            let operands = &remaining[1..len];
            match instruction & 0xffff {
                CAPABILITY => capabilities.push(operands[0]),
                TYPE_INT => integer_types.push((operands[1], operands[2])),
                TYPE_FLOAT => panic!("binary32 word kernel requires no float types"),
                _ => {}
            }
            remaining = &remaining[len..];
        }
        integer_types.sort_unstable();
        assert_eq!(capabilities, [SHADER]);
        assert_eq!(integer_types, types);
    }

    #[test]
    fn indeterminate_drain_requires_terminal_fence_status_to_release() {
        assert!(fence_confirms_release(Ok(true)));
        assert!(fence_confirms_release(Err(vk::Result::ERROR_DEVICE_LOST)));
        assert!(!fence_confirms_release(Ok(false)));
        assert!(!fence_confirms_release(Err(
            vk::Result::ERROR_OUT_OF_HOST_MEMORY
        )));
        assert!(!fence_confirms_release(Err(vk::Result::ERROR_UNKNOWN)));
    }

    #[test]
    fn device_selection_enforces_exact_queue_type_and_cpu_opt_in() {
        let mut properties = vk::PhysicalDeviceProperties {
            device_type: vk::PhysicalDeviceType::INTEGRATED_GPU,
            api_version: vk::API_VERSION_1_1,
            limits: vk::PhysicalDeviceLimits {
                max_compute_work_group_invocations: 64,
                max_compute_work_group_size: [64, 1, 1],
                max_compute_work_group_count: [1024, 1, 1],
                max_storage_buffer_range: MAX_STORAGE_BYTES,
                ..Default::default()
            },
            ..Default::default()
        };
        let families = [
            vk::QueueFamilyProperties {
                queue_count: 1,
                queue_flags: vk::QueueFlags::GRAPHICS,
                ..Default::default()
            },
            vk::QueueFamilyProperties {
                queue_count: 1,
                queue_flags: vk::QueueFlags::COMPUTE,
                ..Default::default()
            },
        ];
        let mut exact = DeviceSelection {
            device_index: 2,
            queue_family_index: 1,
            allow_cpu: false,
        };
        validate_selection(exact, &properties, &families).unwrap();
        assert!(validate_selection(
            DeviceSelection {
                queue_family_index: 0,
                ..exact
            },
            &properties,
            &families
        )
        .is_err());
        assert!(validate_selection(
            DeviceSelection {
                queue_family_index: 2,
                ..exact
            },
            &properties,
            &families
        )
        .is_err());
        properties.device_type = vk::PhysicalDeviceType::CPU;
        assert!(validate_selection(exact, &properties, &families).is_err());
        exact.allow_cpu = true;
        validate_selection(exact, &properties, &families).unwrap();
        properties.limits.max_storage_buffer_range -= 1;
        assert!(validate_selection(exact, &properties, &families).is_err());
    }
}
