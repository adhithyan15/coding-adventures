//! Dedicated coherent memory for the three bounded job buffers.

use std::{ptr, rc::Rc};

use ash::vk;

use super::{vk_call, Device, DriverError};

const MAX_BACKING_BYTES: vk::DeviceSize = 1024 * 1024;

pub(super) struct Buffer {
    device: Rc<Device>,
    pub(super) buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    length: usize,
    backing_bytes: usize,
}

impl Buffer {
    pub(super) fn new(device: Rc<Device>, length: usize) -> Result<Self, DriverError> {
        let mut owner = Self {
            device,
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            length,
            backing_bytes: 0,
        };
        let native = &owner.device.raw;
        let configuration = vk::BufferCreateInfo::builder()
            .size(length as vk::DeviceSize)
            .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        owner.buffer = vk_call("create storage buffer", unsafe {
            native.create_buffer(&configuration, None)
        })?;
        let requirements = unsafe { native.get_buffer_memory_requirements(owner.buffer) };
        if !(length as vk::DeviceSize..=MAX_BACKING_BYTES).contains(&requirements.size) {
            return Err(DriverError::Unavailable(
                "Vulkan buffer needs too much backing memory",
            ));
        }
        owner.backing_bytes = requirements.size as usize;
        let index = memory_type(&owner.device.memory, requirements.memory_type_bits).ok_or(
            DriverError::Unavailable("Vulkan buffer needs host-visible coherent memory"),
        )?;
        let allocation = vk::MemoryAllocateInfo::builder()
            .allocation_size(requirements.size)
            .memory_type_index(index);
        owner.memory = vk_call("allocate storage memory", unsafe {
            native.allocate_memory(&allocation, None)
        })?;
        vk_call("bind storage memory", unsafe {
            native.bind_buffer_memory(owner.buffer, owner.memory, 0)
        })?;
        Ok(owner)
    }

    pub(super) fn write(&mut self, data: &[u8]) -> Result<(), DriverError> {
        self.map(data.len(), |mapped| unsafe {
            ptr::copy_nonoverlapping(data.as_ptr(), mapped, data.len());
        })
    }

    pub(super) fn read(&self, output: &mut [u8]) -> Result<usize, DriverError> {
        self.map(output.len(), |mapped| unsafe {
            ptr::copy_nonoverlapping(mapped, output.as_mut_ptr(), output.len());
        })?;
        Ok(output.len())
    }

    pub(super) fn backing_bytes(&self) -> usize {
        self.backing_bytes
    }

    pub(super) fn read_span(&self, offset: usize, output: &mut [u8]) -> Result<usize, DriverError> {
        self.map_region(offset, output.len(), |mapped| unsafe {
            ptr::copy_nonoverlapping(mapped, output.as_mut_ptr(), output.len());
        })?;
        Ok(output.len())
    }

    fn map(&self, bytes: usize, copy: impl FnOnce(*mut u8)) -> Result<(), DriverError> {
        if bytes != self.length {
            return Err(DriverError::Unavailable(
                "Vulkan transfer size differs from buffer",
            ));
        }
        self.map_region(0, bytes, copy)
    }

    fn map_region(
        &self,
        offset: usize,
        bytes: usize,
        copy: impl FnOnce(*mut u8),
    ) -> Result<(), DriverError> {
        if bytes == 0
            || offset
                .checked_add(bytes)
                .is_none_or(|end| end > self.length)
        {
            return Err(DriverError::Unavailable("Vulkan map exceeds buffer extent"));
        }
        let native = &self.device.raw;
        let mapping = vk_call("map coherent storage memory", unsafe {
            native.map_memory(
                self.memory,
                offset as vk::DeviceSize,
                bytes as vk::DeviceSize,
                vk::MemoryMapFlags::empty(),
            )
        })?;
        if mapping.is_null() {
            unsafe { native.unmap_memory(self.memory) };
            return Err(DriverError::Unavailable(
                "Vulkan returned a null storage mapping",
            ));
        }
        copy(mapping.cast());
        unsafe { native.unmap_memory(self.memory) };
        Ok(())
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            self.device.raw.destroy_buffer(self.buffer, None);
            self.device.raw.free_memory(self.memory, None);
        }
    }
}

fn memory_type(properties: &vk::PhysicalDeviceMemoryProperties, mask: u32) -> Option<u32> {
    let required = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
    properties
        .memory_types
        .iter()
        .take(properties.memory_type_count as usize)
        .enumerate()
        .find(|(i, ty)| mask & (1 << i) != 0 && ty.property_flags.contains(required))
        .map(|(i, _)| i as u32)
}
