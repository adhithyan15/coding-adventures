//! Record a single dispatch and the result's compute-to-host dependency.

use std::{rc::Rc, slice};

use ash::vk;

use super::{vk_call, Buffer, Device, DriverError, I32AddPlan, WORKGROUP_WORDS};

pub(super) struct CommandResources {
    pub(super) device: Rc<Device>,
    lhs: Buffer,
    rhs: Buffer,
    pub(super) output: Buffer,
    pool: vk::CommandPool,
    descriptors: vk::DescriptorPool,
    pub(super) fence: vk::Fence,
    pub(super) command: vk::CommandBuffer,
}

impl Drop for CommandResources {
    fn drop(&mut self) {
        // Destroy the command recording before its bindings and buffers.
        unsafe {
            self.device.raw.destroy_command_pool(self.pool, None);
            self.device
                .raw
                .destroy_descriptor_pool(self.descriptors, None);
            self.device.raw.destroy_fence(self.fence, None);
        }
    }
}

pub(super) fn create_command(
    device: Rc<Device>,
    plan: I32AddPlan,
    inputs: [&[u8]; 2],
) -> Result<CommandResources, DriverError> {
    let bytes = plan.byte_len();
    let mut lhs = Buffer::new(Rc::clone(&device), bytes)?;
    let mut rhs = Buffer::new(Rc::clone(&device), bytes)?;
    lhs.write(inputs[0])?;
    rhs.write(inputs[1])?;
    let output = Buffer::new(Rc::clone(&device), bytes)?;
    let mut job = CommandResources {
        device,
        lhs,
        rhs,
        output,
        pool: vk::CommandPool::null(),
        descriptors: vk::DescriptorPool::null(),
        fence: vk::Fence::null(),
        command: vk::CommandBuffer::null(),
    };
    let native = &job.device.raw;
    job.pool = vk_call("create Add command pool", unsafe {
        native.create_command_pool(
            &vk::CommandPoolCreateInfo::builder()
                .queue_family_index(job.device.family)
                .flags(vk::CommandPoolCreateFlags::TRANSIENT),
            None,
        )
    })?;
    let resources = [vk::DescriptorPoolSize {
        ty: vk::DescriptorType::STORAGE_BUFFER,
        descriptor_count: 3,
    }];
    job.descriptors = vk_call("create Add descriptor pool", unsafe {
        native.create_descriptor_pool(
            &vk::DescriptorPoolCreateInfo::builder()
                .max_sets(1)
                .pool_sizes(&resources),
            None,
        )
    })?;
    let [descriptor] = vk_call("allocate Add descriptors", unsafe {
        native.allocate_descriptor_sets(
            &vk::DescriptorSetAllocateInfo::builder()
                .descriptor_pool(job.descriptors)
                .set_layouts(&[job.device.descriptor_layout]),
        )
    })?
    .try_into()
    .map_err(|_| DriverError::Unavailable("Vulkan returned the wrong descriptor count"))?;
    let buffers = [job.lhs.buffer, job.rhs.buffer, job.output.buffer].map(|buffer| {
        vk::DescriptorBufferInfo {
            buffer,
            offset: 0,
            range: bytes as vk::DeviceSize,
        }
    });
    let writes = [0, 1, 2].map(|i| {
        vk::WriteDescriptorSet::builder()
            .dst_set(descriptor)
            .dst_binding(i)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .buffer_info(slice::from_ref(&buffers[i as usize]))
            .build()
    });
    unsafe { native.update_descriptor_sets(&writes, &[]) };
    let [command] = vk_call("allocate Add command", unsafe {
        native.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::builder()
                .command_pool(job.pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1),
        )
    })?
    .try_into()
    .map_err(|_| DriverError::Unavailable("Vulkan returned the wrong command count"))?;
    job.command = command;
    job.fence = vk_call("create Add fence", unsafe {
        native.create_fence(&vk::FenceCreateInfo::default(), None)
    })?;
    record(&job, descriptor, plan)?;
    Ok(job)
}

fn record(
    job: &CommandResources,
    descriptor: vk::DescriptorSet,
    plan: I32AddPlan,
) -> Result<(), DriverError> {
    let native = &job.device.raw;
    vk_call("begin Add command", unsafe {
        native.begin_command_buffer(
            job.command,
            &vk::CommandBufferBeginInfo::builder()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )
    })?;
    let barrier = vk::BufferMemoryBarrier::builder()
        .src_access_mask(vk::AccessFlags::SHADER_WRITE)
        .dst_access_mask(vk::AccessFlags::HOST_READ)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .buffer(job.output.buffer)
        .offset(0)
        .size(plan.byte_len() as vk::DeviceSize)
        .build();
    unsafe {
        native.cmd_bind_pipeline(
            job.command,
            vk::PipelineBindPoint::COMPUTE,
            job.device.pipeline,
        );
        native.cmd_bind_descriptor_sets(
            job.command,
            vk::PipelineBindPoint::COMPUTE,
            job.device.layout,
            0,
            &[descriptor],
            &[],
        );
        native.cmd_dispatch(
            job.command,
            plan.word_count().div_ceil(WORKGROUP_WORDS),
            1,
            1,
        );
        // A signalled fence orders execution. The barrier also makes
        // the device's storage writes visible to the coherent host mapping.
        native.cmd_pipeline_barrier(
            job.command,
            vk::PipelineStageFlags::COMPUTE_SHADER,
            vk::PipelineStageFlags::HOST,
            vk::DependencyFlags::empty(),
            &[],
            &[barrier],
            &[],
        );
    }
    vk_call("end Add command", unsafe {
        native.end_command_buffer(job.command)
    })
}
