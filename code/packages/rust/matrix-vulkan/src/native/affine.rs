//! Command recording for the fixed resident F32 affine sequence.

use std::{rc::Rc, slice};

use ash::vk;

use crate::{F32AffineDriver, F32AffinePlan, MAX_WORDS, WORD_BYTES, WORKGROUP_WORDS};

use super::{
    vk_call, Buffer, CommandSlot, CommandState, Device, DriverError, Kernel, NativeCommand,
    NativeF32AddDevice, NativeRecording,
};

const MAX_LOGICAL_BYTES: usize = 5 * MAX_WORDS as usize * WORD_BYTES;
const MAX_BACKING_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: usize,
    bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AffineLayout {
    groups: u32,
    scratch: Span,
    prediction: Span,
    arena_bytes: usize,
}

impl AffineLayout {
    fn new(plan: F32AffinePlan, device_alignment: u64) -> Result<Self, DriverError> {
        if !device_alignment.is_power_of_two() || device_alignment > 256 {
            return Err(DriverError::Unavailable(
                "storage alignment outside affine bounds",
            ));
        }
        let alignment = (device_alignment as usize).max(WORD_BYTES);
        let bytes = plan.byte_len();
        let prediction_offset = bytes.div_ceil(alignment) * alignment;
        let arena_bytes = prediction_offset + bytes;
        let logical_bytes = 3 * bytes + arena_bytes;
        if logical_bytes > MAX_LOGICAL_BYTES {
            return Err(DriverError::Unavailable(
                "affine logical storage budget exceeded",
            ));
        }
        Ok(Self {
            groups: plan.word_count().div_ceil(WORKGROUP_WORDS),
            scratch: Span { start: 0, bytes },
            prediction: Span {
                start: prediction_offset,
                bytes,
            },
            arena_bytes,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Begin,
    Mul(u32),
    ScratchVisibleToAdd(Span),
    Add(u32),
    PredictionVisibleToHost(Span),
    Finish,
}

trait Recorder {
    fn append(&mut self, step: Step) -> Result<(), DriverError>;
}

/// The recorder is owned until encoding finishes. Any refusal drops the
/// unsubmitted command and its associated resources before returning.
fn record<R: Recorder>(mut recorder: R, layout: AffineLayout) -> Result<R, DriverError> {
    for step in [
        Step::Begin,
        Step::Mul(layout.groups),
        Step::ScratchVisibleToAdd(layout.scratch),
        Step::Add(layout.groups),
        Step::PredictionVisibleToHost(layout.prediction),
        Step::Finish,
    ] {
        recorder.append(step)?;
    }
    Ok(recorder)
}

impl F32AffineDriver for NativeF32AddDevice {
    fn prepare_affine(
        &mut self,
        plan: F32AffinePlan,
        inputs: [&[u8]; 3],
    ) -> Result<NativeCommand, DriverError> {
        self.0.ensure_usable()?;
        plan.layout
            .validate_inputs(inputs)
            .map_err(|_| DriverError::Unavailable("affine input lengths differ from the plan"))?;
        let layout = AffineLayout::new(plan, self.0.device.storage_alignment)?;
        let slot = CommandSlot::reserve(&self.0.device)?;
        let built = AffineJob::new(Rc::clone(&self.0.device), layout, inputs)
            .and_then(|job| record(job, layout));
        if matches!(&built, Err(DriverError::DeviceLost)) {
            self.0.device.usable.set(false);
        }
        Ok(NativeCommand {
            resources: Some(NativeRecording::Affine(built?)),
            state: CommandState::Prepared,
            _slot: slot,
        })
    }
}

pub(super) struct AffineJob {
    pub(super) device: Rc<Device>,
    layout: AffineLayout,
    inputs: [Buffer; 3],
    arena: Buffer,
    pool: vk::CommandPool,
    descriptor_pool: vk::DescriptorPool,
    descriptors: [vk::DescriptorSet; 2],
    pub(super) command: vk::CommandBuffer,
    pub(super) fence: vk::Fence,
    read: bool,
}

impl Drop for AffineJob {
    fn drop(&mut self) {
        unsafe {
            self.device.raw.destroy_command_pool(self.pool, None);
            self.device
                .raw
                .destroy_descriptor_pool(self.descriptor_pool, None);
            self.device.raw.destroy_fence(self.fence, None);
        }
    }
}

impl AffineJob {
    fn new(
        device: Rc<Device>,
        layout: AffineLayout,
        payloads: [&[u8]; 3],
    ) -> Result<Self, DriverError> {
        let bytes = layout.scratch.bytes;
        let mut inputs = [
            Buffer::new(Rc::clone(&device), bytes)?,
            Buffer::new(Rc::clone(&device), bytes)?,
            Buffer::new(Rc::clone(&device), bytes)?,
        ];
        for (input, payload) in inputs.iter_mut().zip(payloads) {
            input.write(payload)?;
        }
        let mut job = Self {
            arena: Buffer::new(Rc::clone(&device), layout.arena_bytes)?,
            device,
            layout,
            inputs,
            pool: vk::CommandPool::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            descriptors: [vk::DescriptorSet::null(); 2],
            command: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            read: false,
        };
        if job.backing_bytes() > MAX_BACKING_BYTES {
            return Err(DriverError::Unavailable(
                "affine backing memory limit exceeded",
            ));
        }
        let native = &job.device.raw;
        job.pool = vk_call("create affine command pool", unsafe {
            native.create_command_pool(
                &vk::CommandPoolCreateInfo::builder()
                    .queue_family_index(job.device.family)
                    .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                None,
            )
        })?;
        let counts = [vk::DescriptorPoolSize {
            ty: vk::DescriptorType::STORAGE_BUFFER,
            descriptor_count: 6,
        }];
        job.descriptor_pool = vk_call("create affine descriptor pool", unsafe {
            native.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::builder()
                    .max_sets(2)
                    .pool_sizes(&counts),
                None,
            )
        })?;
        job.descriptors = vk_call("allocate affine descriptors", unsafe {
            native.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::builder()
                    .descriptor_pool(job.descriptor_pool)
                    .set_layouts(&[job.device.descriptor_layout; 2]),
            )
        })?
        .try_into()
        .map_err(|_| DriverError::Unavailable("wrong affine descriptor count"))?;
        job.bind_descriptors();
        let [command] = vk_call("allocate affine command", unsafe {
            native.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::builder()
                    .command_pool(job.pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
        })?
        .try_into()
        .map_err(|_| DriverError::Unavailable("wrong affine command count"))?;
        job.command = command;
        job.fence = vk_call("create affine fence", unsafe {
            native.create_fence(&vk::FenceCreateInfo::default(), None)
        })?;
        Ok(job)
    }

    pub(super) fn readback(&mut self, output: &mut [u8]) -> Result<usize, DriverError> {
        let prediction = self.layout.prediction;
        if self.read {
            return Err(DriverError::Unavailable("affine prediction already read"));
        }
        if output.len() != prediction.bytes {
            return Err(DriverError::Unavailable(
                "prediction extent differs from the plan",
            ));
        }
        let bytes = self.arena.read_span(prediction.start, output)?;
        self.read = true;
        Ok(bytes)
    }

    fn backing_bytes(&self) -> usize {
        self.arena.backing_bytes() + self.inputs.iter().map(Buffer::backing_bytes).sum::<usize>()
    }

    fn bind_descriptors(&self) {
        let info = |buffer, offset| vk::DescriptorBufferInfo {
            buffer,
            offset: offset as u64,
            range: self.layout.scratch.bytes as u64,
        };
        let scratch = info(self.arena.buffer, self.layout.scratch.start);
        let bindings = [
            info(self.inputs[0].buffer, 0),
            info(self.inputs[1].buffer, 0),
            scratch,
            scratch,
            info(self.inputs[2].buffer, 0),
            info(self.arena.buffer, self.layout.prediction.start),
        ];
        let writes: [_; 6] = std::array::from_fn(|index| {
            vk::WriteDescriptorSet::builder()
                .dst_set(self.descriptors[index / 3])
                .dst_binding((index % 3) as u32)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(slice::from_ref(&bindings[index]))
                .build()
        });
        unsafe { self.device.raw.update_descriptor_sets(&writes, &[]) };
    }

    fn dispatch(&self, kernel: Kernel, set: usize, groups: u32) {
        unsafe {
            let raw = &self.device.raw;
            raw.cmd_bind_pipeline(
                self.command,
                vk::PipelineBindPoint::COMPUTE,
                self.device.pipeline(kernel),
            );
            raw.cmd_bind_descriptor_sets(
                self.command,
                vk::PipelineBindPoint::COMPUTE,
                self.device.layout,
                0,
                &[self.descriptors[set]],
                &[],
            );
            raw.cmd_dispatch(self.command, groups, 1, 1);
        }
    }

    fn dependency(&self, affected: Span, stage: vk::PipelineStageFlags, access: vk::AccessFlags) {
        let barrier = vk::BufferMemoryBarrier::builder()
            .src_access_mask(vk::AccessFlags::SHADER_WRITE)
            .dst_access_mask(access)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(self.arena.buffer)
            .offset(affected.start as u64)
            .size(affected.bytes as u64)
            .build();
        unsafe {
            self.device.raw.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                stage,
                vk::DependencyFlags::empty(),
                &[],
                &[barrier],
                &[],
            );
        }
    }
}

impl Recorder for AffineJob {
    fn append(&mut self, step: Step) -> Result<(), DriverError> {
        match step {
            Step::Begin => vk_call("begin affine command", unsafe {
                self.device.raw.begin_command_buffer(
                    self.command,
                    &vk::CommandBufferBeginInfo::builder()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
            })?,
            Step::Mul(groups) => self.dispatch(Kernel::F32Mul, 0, groups),
            Step::ScratchVisibleToAdd(range) => {
                self.dependency(
                    range,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::AccessFlags::SHADER_READ,
                );
            }
            Step::Add(groups) => self.dispatch(Kernel::F32Add, 1, groups),
            Step::PredictionVisibleToHost(range) => {
                self.dependency(
                    range,
                    vk::PipelineStageFlags::HOST,
                    vk::AccessFlags::HOST_READ,
                );
            }
            Step::Finish => vk_call("end affine command", unsafe {
                self.device.raw.end_command_buffer(self.command)
            })?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    #[derive(Default)]
    struct Events {
        owned: bool,
        attempted: Vec<Step>,
        releases: usize,
        submissions: usize,
    }

    struct Fake {
        events: Rc<RefCell<Events>>,
        refuse: Option<Step>,
    }

    impl Fake {
        fn acquire(events: &Rc<RefCell<Events>>, refuse: Option<Step>) -> Option<Self> {
            let mut trace = events.borrow_mut();
            if trace.owned {
                return None;
            }
            trace.owned = true;
            trace.attempted.clear();
            Some(Self {
                events: Rc::clone(events),
                refuse,
            })
        }

        fn submit(&self, layout: AffineLayout) -> bool {
            let expected = [
                Step::Begin,
                Step::Mul(layout.groups),
                Step::ScratchVisibleToAdd(layout.scratch),
                Step::Add(layout.groups),
                Step::PredictionVisibleToHost(layout.prediction),
                Step::Finish,
            ];
            let mut events = self.events.borrow_mut();
            let safe = events.attempted == expected;
            events.submissions += usize::from(safe);
            safe
        }
    }

    impl Recorder for Fake {
        fn append(&mut self, step: Step) -> Result<(), DriverError> {
            self.events.borrow_mut().attempted.push(step);
            if self.refuse == Some(step) {
                return Err(DriverError::Unavailable("injected recorder refusal"));
            }
            Ok(())
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let mut events = self.events.borrow_mut();
            events.owned = false;
            events.releases += 1;
        }
    }

    #[test]
    fn cancellation_and_late_refusal_drop_unsubmitted_commands_then_permit_clean_retry() {
        let layout = geometry(65, 256).unwrap();
        let events = Rc::new(RefCell::new(Events::default()));
        for stop in [
            Step::Begin,
            Step::ScratchVisibleToAdd(layout.scratch),
            Step::Add(2),
            Step::Finish,
        ] {
            let fixture = Fake::acquire(&events, Some(stop)).unwrap();
            assert!(Fake::acquire(&events, None).is_none());
            assert!(record(fixture, layout).is_err());
            assert_eq!(events.borrow().attempted.last(), Some(&stop));
            assert_eq!(events.borrow().submissions, 0);
            assert!(!events.borrow().owned);
        }
        let ready = record(Fake::acquire(&events, None).unwrap(), layout).unwrap();
        assert!(ready.submit(layout));
        drop(ready);
        assert_eq!(events.borrow().releases, 5);
        assert_eq!(events.borrow().submissions, 1);
    }

    #[test]
    fn fake_submission_rejects_a_missing_compute_dependency_or_aliased_output() {
        let layout = geometry(65, 256).unwrap();
        let events = Rc::new(RefCell::new(Events::default()));
        let ready = record(Fake::acquire(&events, None).unwrap(), layout).unwrap();
        events.borrow_mut().attempted.remove(2);
        assert!(!ready.submit(layout));
        drop(ready);
        let ready = record(Fake::acquire(&events, None).unwrap(), layout).unwrap();
        events.borrow_mut().attempted[4] = Step::PredictionVisibleToHost(layout.scratch);
        assert!(!ready.submit(layout));
        assert_eq!(events.borrow().submissions, 0);
    }

    #[test]
    fn every_admitted_length_and_alignment_has_disjoint_in_range_packed_outputs() {
        let mut maxima = (0, 0);
        for alignment in (0..=8).map(|power| 1u64 << power) {
            for words in 1..=MAX_WORDS {
                let layout = geometry(words, alignment).unwrap();
                assert_eq!(layout.scratch.start, 0);
                assert_eq!(
                    layout.prediction.start % (alignment as usize).max(WORD_BYTES),
                    0
                );
                assert!((layout.scratch.start + layout.scratch.bytes) <= layout.prediction.start);
                assert_eq!(
                    layout.prediction.start + layout.prediction.bytes,
                    layout.arena_bytes
                );
                assert!(layout.groups * WORKGROUP_WORDS >= words);
                maxima.0 = maxima.0.max(layout.arena_bytes);
                maxima.1 = maxima.1.max(3 * layout.scratch.bytes + layout.arena_bytes);
            }
        }
        assert_eq!(maxima, (524_288, MAX_LOGICAL_BYTES));
        for rejected in [0, 3, 512, u64::MAX] {
            assert!(geometry(1, rejected).is_err());
        }
    }

    fn geometry(words: u32, alignment: u64) -> Result<AffineLayout, DriverError> {
        AffineLayout::new(
            F32AffinePlan {
                layout: crate::BinaryLayout { words },
            },
            alignment,
        )
    }
}
