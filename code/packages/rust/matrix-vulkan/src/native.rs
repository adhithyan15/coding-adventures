//! Explicit Vulkan 1.1 device setup and one offscreen compute pipeline.

use std::{cell::Cell, ffi::CStr, rc::Rc};

use ash::vk;

pub use ash::Entry as VulkanEntry;

use crate::{
    AddDriver, DriverError, FenceState, I32AddPlan, MAX_WORDS, WORD_BYTES, WORKGROUP_WORDS,
};

mod job;
mod storage;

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
    descriptor_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    usable: Cell<bool>,
    active: Cell<bool>,
}

impl Drop for Device {
    fn drop(&mut self) {
        // Commands hold this device alive until their resources are released.
        unsafe {
            self.raw.destroy_pipeline(self.pipeline, None);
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
            descriptor_layout: vk::DescriptorSetLayout::null(),
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            usable: Cell::new(true),
            active: Cell::new(false),
        };
        device.create_pipeline()?;
        Ok(Self {
            device: Rc::new(device),
        })
    }

    pub fn device_info(&self) -> &DeviceInfo {
        &self.device.info
    }

    fn check_command(&self, command: &NativeCommand) -> Result<(), DriverError> {
        if !Rc::ptr_eq(&self.device, &command.resources().device) {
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
    fn create_pipeline(&mut self) -> Result<(), DriverError> {
        let source = include_str!("add_i32.wgsl");
        let module = naga::front::wgsl::parse_str(source)
            .map_err(|_| DriverError::Unavailable("fixed Add WGSL parsing failed"))?;
        let validation = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|_| DriverError::Unavailable("fixed Add WGSL validation failed"))?;
        let words = naga::back::spv::write_vec(
            &module,
            &validation,
            &naga::back::spv::Options::default(),
            Some(&naga::back::spv::PipelineOptions {
                shader_stage: naga::ShaderStage::Compute,
                entry_point: "add_i32".into(),
            }),
        )
        .map_err(|_| DriverError::Unavailable("fixed Add SPIR-V emission failed"))?;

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
        let shader = vk_call("create Add shader module", unsafe {
            self.raw
                .create_shader_module(&vk::ShaderModuleCreateInfo::builder().code(&words), None)
        })?;
        let stage = vk::PipelineShaderStageCreateInfo::builder()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(shader)
            .name(c"add_i32")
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
            Ok(pipelines) => {
                self.pipeline = pipelines[0];
                Ok(())
            }
            Err((partial, error)) => {
                for pipeline in partial {
                    unsafe { self.raw.destroy_pipeline(pipeline, None) };
                }
                Err(driver_error("create Add pipeline", error))
            }
        }
    }
}

/// Owns the allocations referenced by one command buffer.
pub struct NativeCommand {
    resources: Option<CommandResources>,
    state: CommandState,
    _slot: CommandSlot,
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
    fn resources(&self) -> &CommandResources {
        self.resources
            .as_ref()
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
            match unsafe { resources.device.raw.device_wait_idle() } {
                Ok(()) => {}
                Err(vk::Result::ERROR_DEVICE_LOST) => resources.device.usable.set(false),
                Err(_) => {
                    resources.device.usable.set(false);
                    let fence = unsafe { resources.device.raw.get_fence_status(resources.fence) };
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
        self.ensure_usable()?;
        plan.validate_inputs(inputs)
            .map_err(|_| DriverError::Unavailable("Add input lengths differ from the plan"))?;
        let slot = CommandSlot::reserve(&self.device)?;
        let result = create_command(Rc::clone(&self.device), plan, inputs);
        if matches!(&result, Err(DriverError::DeviceLost)) {
            self.device.usable.set(false);
        }
        Ok(NativeCommand {
            resources: Some(result?),
            state: CommandState::Prepared,
            _slot: slot,
        })
    }

    fn submit(&mut self, command: &mut NativeCommand) -> Result<(), DriverError> {
        self.check_command(command)?;
        if command.state != CommandState::Prepared {
            return Err(DriverError::Unavailable("command was already submitted"));
        }
        let result = {
            let resources = command.resources();
            let commands = [resources.command];
            let submission = vk::SubmitInfo::builder().command_buffers(&commands).build();
            unsafe {
                self.device
                    .raw
                    .queue_submit(self.device.queue, &[submission], resources.fence)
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
            Err(error) => Err(driver_error("submit Add", error)),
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
        let fence = command.resources().fence;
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
            Err(error) => Err(driver_error("wait for Add", error)),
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
        let readback = command.resources().output.read(output);
        if matches!(&readback, Err(DriverError::DeviceLost)) {
            self.device.usable.set(false);
        }
        readback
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
