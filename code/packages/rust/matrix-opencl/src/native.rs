//! Explicit OpenCL 1.2 bindings for the fixed binary32 Add kernel.

use std::ffi::{c_char, c_void, CStr};
use std::mem::size_of;
use std::ptr::{self, NonNull};
use std::sync::Arc;

pub use libloading::Library as OpenClLibrary;

use crate::plan::BinaryKernel;
use crate::{AddDevice, DeviceError, MulDevice, MAX_BUFFER};

type Handle = *mut c_void;
type Release = unsafe extern "system" fn(Handle) -> i32;
type ContextNotify = unsafe extern "system" fn(*const c_char, *const c_void, usize, Handle);
type BuildNotify = unsafe extern "system" fn(Handle, Handle);

const GPU_DEVICE: u64 = 4;
const CONTEXT_PLATFORM: isize = 0x1084;
const CPU_DEVICE: u64 = 2;
const BLOCKING: u32 = 1;
const READ_WRITE: u64 = 1;
const MAX_DEVICES: usize = 16;
const FP_INF_NAN_AND_NEAREST: u64 = 6;

macro_rules! opencl_api {
    ($($field:ident: $signature:ty => $name:literal),+ $(,)?) => {
        struct Api {
            $($field: $signature,)+
            _library: OpenClLibrary,
        }

        impl Api {
            // The caller vouches for the driver ABI; keeping the library in
            // this object prevents live handles from outliving its symbols.
            unsafe fn load(library: OpenClLibrary) -> Result<Arc<Self>, DeviceError> {
                Ok(Arc::new(Self {
                    $($field: *unsafe { library.get::<$signature>($name) }
                        .map_err(|_| DeviceError::Unavailable("missing required OpenCL 1.2 symbol"))?,)+
                    _library: library,
                }))
            }
        }
    };
}

opencl_api! {
    platforms: unsafe extern "system" fn(u32, *mut Handle, *mut u32) -> i32
        => b"clGetPlatformIDs\0",
    devices: unsafe extern "system" fn(Handle, u64, u32, *mut Handle, *mut u32) -> i32
        => b"clGetDeviceIDs\0",
    device_info: unsafe extern "system" fn(Handle, u32, usize, Handle, *mut usize) -> i32
        => b"clGetDeviceInfo\0",
    create_context: unsafe extern "system" fn(*const isize, u32, *const Handle, Option<ContextNotify>, Handle, *mut i32) -> Handle
        => b"clCreateContext\0",
    create_queue: unsafe extern "system" fn(Handle, Handle, u64, *mut i32) -> Handle
        => b"clCreateCommandQueue\0",
    create_program: unsafe extern "system" fn(Handle, u32, *const *const c_char, *const usize, *mut i32) -> Handle
        => b"clCreateProgramWithSource\0",
    build_program: unsafe extern "system" fn(Handle, u32, *const Handle, *const c_char, Option<BuildNotify>, Handle) -> i32
        => b"clBuildProgram\0",
    create_kernel: unsafe extern "system" fn(Handle, *const c_char, *mut i32) -> Handle
        => b"clCreateKernel\0",
    create_buffer: unsafe extern "system" fn(Handle, u64, usize, Handle, *mut i32) -> Handle
        => b"clCreateBuffer\0",
    fill: unsafe extern "system" fn(Handle, Handle, *const c_void, usize, usize, usize, u32, *const Handle, *mut Handle) -> i32
        => b"clEnqueueFillBuffer\0",
    write: unsafe extern "system" fn(Handle, Handle, u32, usize, usize, *const c_void, u32, *const Handle, *mut Handle) -> i32
        => b"clEnqueueWriteBuffer\0",
    read: unsafe extern "system" fn(Handle, Handle, u32, usize, usize, Handle, u32, *const Handle, *mut Handle) -> i32
        => b"clEnqueueReadBuffer\0",
    argument: unsafe extern "system" fn(Handle, u32, usize, *const c_void) -> i32
        => b"clSetKernelArg\0",
    dispatch: unsafe extern "system" fn(Handle, Handle, u32, *const usize, *const usize, *const usize, u32, *const Handle, *mut Handle) -> i32
        => b"clEnqueueNDRangeKernel\0",
    wait: unsafe extern "system" fn(u32, *const Handle) -> i32
        => b"clWaitForEvents\0",
    release_event: Release => b"clReleaseEvent\0",
    release_context: Release => b"clReleaseContext\0",
    release_queue: Release => b"clReleaseCommandQueue\0",
    release_program: Release => b"clReleaseProgram\0",
    release_kernel: Release => b"clReleaseKernel\0",
    release_memory: Release => b"clReleaseMemObject\0",
}

struct Owned {
    raw: NonNull<c_void>,
    release: Release,
    _api: Arc<Api>,
}

// OpenCL reference-counted handles may move between host threads. Rust never
// dereferences a handle; mutating queue/kernel calls require &mut NativeDevice.
unsafe impl Send for Owned {}

impl Owned {
    fn create(
        api: &Arc<Api>,
        release: Release,
        operation: &'static str,
        create: impl FnOnce(&mut i32) -> Handle,
    ) -> Result<Self, DeviceError> {
        let mut status = 0;
        let raw = create(&mut status);
        check(status, operation)?;
        Ok(Self {
            raw: NonNull::new(raw)
                .ok_or(DeviceError::Unavailable("driver returned a null handle"))?,
            release,
            _api: Arc::clone(api),
        })
    }

    fn raw(&self) -> Handle {
        self.raw.as_ptr()
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // This handle owns one reference, with its driver library still loaded.
        unsafe { (self.release)(self.raw()) };
    }
}

/// One selected GPU, an in-order queue, and the fixed Add kernel.
pub struct NativeDevice {
    kernel: Owned,
    queue: Owned,
    context: Owned,
    api: Arc<Api>,
    owner: Arc<()>,
    name: String,
    usable: bool,
}

/// A selected native GPU with successfully compiled Add and Mul kernels.
pub struct NativeMulDevice {
    multiply: Owned,
    add: NativeDevice,
}

pub struct NativeBuffer {
    memory: Owned,
    owner: Arc<()>,
    length: usize,
}

impl NativeDevice {
    /// Resolve an already opened driver and select a GPU by explicit index.
    ///
    /// # Safety
    ///
    /// The caller must supply a trusted library providing the standard OpenCL
    /// 1.2 ABI for every resolved symbol. This crate never opens a library.
    pub unsafe fn from_library(
        library: OpenClLibrary,
        platform_index: usize,
        gpu_index: usize,
    ) -> Result<Self, DeviceError> {
        let (device, ()) =
            unsafe { Self::initialize(library, platform_index, gpu_index, |_, _, _| Ok(()))? };
        Ok(device)
    }

    unsafe fn initialize<Extra>(
        library: OpenClLibrary,
        platform_index: usize,
        gpu_index: usize,
        extension: impl FnOnce(&Arc<Api>, &Owned, Handle) -> Result<Extra, DeviceError>,
    ) -> Result<(Self, Extra), DeviceError> {
        let api = unsafe { Api::load(library)? };
        let (platform, device) = select_gpu(&api, platform_index, gpu_index)?;
        let properties = [CONTEXT_PLATFORM, platform as isize, 0];
        let context = Owned::create(
            &api,
            api.release_context,
            "create context",
            |status| unsafe {
                (api.create_context)(
                    properties.as_ptr(),
                    1,
                    &device,
                    None,
                    ptr::null_mut(),
                    status,
                )
            },
        )?;
        let queue = Owned::create(&api, api.release_queue, "create queue", |status| unsafe {
            (api.create_queue)(context.raw(), device, 0, status)
        })?;
        let kernel = build_kernel(
            &api,
            &context,
            device,
            include_bytes!("add.cl"),
            c"add_f32",
            "build Add kernel",
        )?;
        let extra = extension(&api, &context, device)?;
        let mut name = [0u8; 256];
        check(
            unsafe {
                (api.device_info)(
                    device,
                    0x102b,
                    name.len(),
                    name.as_mut_ptr().cast(),
                    ptr::null_mut(),
                )
            },
            "query device name",
        )?;
        let name = CStr::from_bytes_until_nul(&name)
            .map_err(|_| DeviceError::Unavailable("invalid OpenCL device name"))?
            .to_string_lossy()
            .into_owned();
        Ok((
            Self {
                kernel,
                queue,
                context,
                api,
                owner: Arc::new(()),
                name,
                usable: true,
            },
            extra,
        ))
    }

    pub fn device_name(&self) -> &str {
        &self.name
    }

    fn validate_range(
        &self,
        buffer: &NativeBuffer,
        offset: usize,
        length: usize,
    ) -> Result<(), DeviceError> {
        if !Arc::ptr_eq(&buffer.owner, &self.owner) {
            return Err(DeviceError::Unavailable(
                "buffer belongs to another OpenCL context",
            ));
        }
        if offset
            .checked_add(length)
            .is_none_or(|end| end > buffer.length)
        {
            return Err(DeviceError::Unavailable(
                "buffer range exceeds OpenCL allocation",
            ));
        }
        Ok(())
    }

    fn launch_binary(
        &mut self,
        kernel: Handle,
        kind: BinaryKernel,
        buffers: [&NativeBuffer; 3],
        elements: usize,
    ) -> Result<(), DeviceError> {
        let bytes = elements
            .checked_mul(4)
            .ok_or(DeviceError::Unavailable("OpenCL element count overflow"))?;
        for buffer in buffers {
            self.validate_range(buffer, 0, bytes)?;
        }
        let (operation, alias_error) = match kind {
            BinaryKernel::Add => ("dispatch Add", "OpenCL Add output must have its own buffer"),
            BinaryKernel::Mul => ("dispatch Mul", "OpenCL Mul output must have its own buffer"),
        };
        let [lhs, rhs, output] = buffers;
        if lhs.memory.raw() == output.memory.raw() || rhs.memory.raw() == output.memory.raw() {
            return Err(DeviceError::Unavailable(alias_error));
        }
        if elements == 0 {
            return Ok(());
        }
        self.ensure_usable()?;
        for (index, buffer) in buffers.into_iter().enumerate() {
            let handle = buffer.memory.raw();
            check(
                unsafe {
                    (self.api.argument)(
                        kernel,
                        index as u32,
                        size_of::<Handle>(),
                        ptr::from_ref(&handle).cast(),
                    )
                },
                "bind tensor",
            )?;
        }
        self.complete(operation, |api, queue, event| unsafe {
            (api.dispatch)(
                queue,
                kernel,
                1,
                ptr::null(),
                &elements,
                ptr::null(),
                0,
                ptr::null(),
                event,
            )
        })
    }

    fn ensure_usable(&self) -> Result<(), DeviceError> {
        if self.usable {
            Ok(())
        } else {
            Err(DeviceError::Unavailable("OpenCL queue completion failed"))
        }
    }

    fn complete(
        &mut self,
        operation: &'static str,
        enqueue: impl FnOnce(&Api, Handle, *mut Handle) -> i32,
    ) -> Result<(), DeviceError> {
        self.ensure_usable()?;
        let mut raw = ptr::null_mut();
        check(enqueue(&self.api, self.queue.raw(), &mut raw), operation)?;
        let Some(raw) = NonNull::new(raw) else {
            self.usable = false;
            return Err(DeviceError::Unavailable(
                "driver returned no completion event",
            ));
        };
        let event = Owned {
            raw,
            release: self.api.release_event,
            _api: Arc::clone(&self.api),
        };
        let result = check(
            unsafe { (self.api.wait)(1, &event.raw()) },
            "wait for OpenCL command",
        );
        if result.is_err() {
            self.usable = false;
        }
        result
    }
}

impl AddDevice for NativeDevice {
    type Buffer = NativeBuffer;

    fn allocate(&mut self, bytes: usize) -> Result<NativeBuffer, DeviceError> {
        if !(1..=MAX_BUFFER).contains(&bytes) {
            return Err(DeviceError::Unavailable("invalid OpenCL allocation size"));
        }
        self.ensure_usable()?;
        let memory = Owned::create(
            &self.api,
            self.api.release_memory,
            "allocate buffer",
            |status| unsafe {
                (self.api.create_buffer)(
                    self.context.raw(),
                    READ_WRITE,
                    bytes,
                    ptr::null_mut(),
                    status,
                )
            },
        )?;
        // Clear undefined device bytes before making a buffer downloadable.
        let zero = 0_u8;
        self.complete("clear buffer", |api, queue, event| unsafe {
            (api.fill)(
                queue,
                memory.raw(),
                ptr::from_ref(&zero).cast(),
                1,
                0,
                bytes,
                0,
                ptr::null(),
                event,
            )
        })?;
        Ok(NativeBuffer {
            memory,
            owner: Arc::clone(&self.owner),
            length: bytes,
        })
    }

    fn upload(
        &mut self,
        buffer: &NativeBuffer,
        offset: usize,
        data: &[u8],
    ) -> Result<(), DeviceError> {
        self.validate_range(buffer, offset, data.len())?;
        if data.is_empty() {
            return Ok(());
        }
        // Blocking writes finish reading the borrowed host bytes before return.
        self.complete("upload buffer", |api, queue, event| unsafe {
            (api.write)(
                queue,
                buffer.memory.raw(),
                BLOCKING,
                offset,
                data.len(),
                data.as_ptr().cast(),
                0,
                ptr::null(),
                event,
            )
        })
    }

    fn download(
        &mut self,
        buffer: &NativeBuffer,
        offset: usize,
        data: &mut [u8],
    ) -> Result<(), DeviceError> {
        self.validate_range(buffer, offset, data.len())?;
        if data.is_empty() {
            return Ok(());
        }
        self.complete("download buffer", |api, queue, event| unsafe {
            (api.read)(
                queue,
                buffer.memory.raw(),
                BLOCKING,
                offset,
                data.len(),
                data.as_mut_ptr().cast(),
                0,
                ptr::null(),
                event,
            )
        })
    }

    fn add(
        &mut self,
        lhs: &NativeBuffer,
        rhs: &NativeBuffer,
        output: &NativeBuffer,
        elements: usize,
    ) -> Result<(), DeviceError> {
        self.launch_binary(
            self.kernel.raw(),
            BinaryKernel::Add,
            [lhs, rhs, output],
            elements,
        )
    }
}

impl NativeMulDevice {
    /// Resolve an already opened driver and compile Add and Mul on an explicit GPU.
    ///
    /// # Safety
    ///
    /// The caller must supply a trusted library providing the standard OpenCL
    /// 1.2 ABI for every resolved symbol.
    pub unsafe fn from_library(
        library: OpenClLibrary,
        platform_index: usize,
        gpu_index: usize,
    ) -> Result<Self, DeviceError> {
        let (add, multiply) = unsafe {
            NativeDevice::initialize(
                library,
                platform_index,
                gpu_index,
                |api, context, device| {
                    build_kernel(
                        api,
                        context,
                        device,
                        include_bytes!("multiply.cl"),
                        c"multiply_f32",
                        "build Mul kernel",
                    )
                },
            )?
        };
        Ok(Self { multiply, add })
    }

    pub fn device_name(&self) -> &str {
        self.add.device_name()
    }
}

impl AddDevice for NativeMulDevice {
    type Buffer = NativeBuffer;

    fn allocate(&mut self, bytes: usize) -> Result<NativeBuffer, DeviceError> {
        self.add.allocate(bytes)
    }

    fn upload(
        &mut self,
        buffer: &NativeBuffer,
        offset: usize,
        data: &[u8],
    ) -> Result<(), DeviceError> {
        self.add.upload(buffer, offset, data)
    }

    fn download(
        &mut self,
        buffer: &NativeBuffer,
        offset: usize,
        data: &mut [u8],
    ) -> Result<(), DeviceError> {
        self.add.download(buffer, offset, data)
    }

    fn add(
        &mut self,
        lhs: &NativeBuffer,
        rhs: &NativeBuffer,
        output: &NativeBuffer,
        elements: usize,
    ) -> Result<(), DeviceError> {
        self.add.add(lhs, rhs, output, elements)
    }
}

impl MulDevice for NativeMulDevice {
    fn mul(
        &mut self,
        lhs: &NativeBuffer,
        rhs: &NativeBuffer,
        output: &NativeBuffer,
        elements: usize,
    ) -> Result<(), DeviceError> {
        self.add.launch_binary(
            self.multiply.raw(),
            BinaryKernel::Mul,
            [lhs, rhs, output],
            elements,
        )
    }
}

fn build_kernel(
    api: &Arc<Api>,
    context: &Owned,
    device: Handle,
    source: &[u8],
    symbol: &CStr,
    build_operation: &'static str,
) -> Result<Owned, DeviceError> {
    let program = Owned::create(
        api,
        api.release_program,
        "create program",
        |status| unsafe {
            (api.create_program)(
                context.raw(),
                1,
                &source.as_ptr().cast(),
                &source.len(),
                status,
            )
        },
    )?;
    check(
        unsafe {
            (api.build_program)(
                program.raw(),
                1,
                &device,
                c"-cl-std=CL1.2".as_ptr(),
                None,
                ptr::null_mut(),
            )
        },
        build_operation,
    )?;
    Owned::create(api, api.release_kernel, "create kernel", |status| unsafe {
        (api.create_kernel)(program.raw(), symbol.as_ptr(), status)
    })
}

fn select_gpu(
    api: &Api,
    platform_index: usize,
    gpu_index: usize,
) -> Result<(Handle, Handle), DeviceError> {
    if platform_index >= MAX_DEVICES || gpu_index >= MAX_DEVICES {
        return Err(DeviceError::Unavailable(
            "platform or GPU index exceeds discovery bound",
        ));
    }
    let mut handles = [ptr::null_mut(); MAX_DEVICES];
    let mut count = 0;
    let status = unsafe { (api.platforms)(MAX_DEVICES as u32, handles.as_mut_ptr(), &mut count) };
    // ICD loaders can exist on hosts without an installed OpenCL platform.
    if status == -1001 {
        return Err(DeviceError::Unavailable("no OpenCL platforms"));
    }
    check(status, "enumerate platforms")?;
    let platform = selected(&handles, platform_index, count)?;
    handles.fill(ptr::null_mut());
    count = 0;
    let status = unsafe {
        (api.devices)(
            platform,
            GPU_DEVICE,
            MAX_DEVICES as u32,
            handles.as_mut_ptr(),
            &mut count,
        )
    };
    if status == -1 {
        return Err(DeviceError::Unavailable(
            "selected platform has no OpenCL GPU",
        ));
    }
    check(status, "enumerate GPUs")?;
    let device = selected(&handles, gpu_index, count)?;
    let kind: u64 = u64::from_ne_bytes(device_info(api, device, 0x1000)?);
    let max_alloc: u64 = u64::from_ne_bytes(device_info(api, device, 0x1010)?);
    let float_capabilities: u64 = u64::from_ne_bytes(device_info(api, device, 0x101b)?);
    let little_endian: u32 = u32::from_ne_bytes(device_info(api, device, 0x1026)?);
    let available: u32 = u32::from_ne_bytes(device_info(api, device, 0x1027)?);
    let compiler: u32 = u32::from_ne_bytes(device_info(api, device, 0x1028)?);
    if kind & GPU_DEVICE == 0
        || kind & CPU_DEVICE != 0
        || max_alloc < MAX_BUFFER as u64
        || float_capabilities & FP_INF_NAN_AND_NEAREST != FP_INF_NAN_AND_NEAREST
        || little_endian != 1
        || available != 1
        || compiler != 1
    {
        return Err(DeviceError::Unavailable(
            "selected GPU does not meet the OpenCL Add profile",
        ));
    }
    Ok((platform, device))
}

fn selected(
    handles: &[Handle; MAX_DEVICES],
    index: usize,
    count: u32,
) -> Result<Handle, DeviceError> {
    if index >= count as usize || handles[index].is_null() {
        return Err(DeviceError::Unavailable(
            "selected OpenCL platform or GPU does not exist",
        ));
    }
    Ok(handles[index])
}

fn device_info<const N: usize>(
    api: &Api,
    device: Handle,
    field: u32,
) -> Result<[u8; N], DeviceError> {
    let mut bytes = [0_u8; N];
    check(
        unsafe {
            (api.device_info)(
                device,
                field,
                bytes.len(),
                bytes.as_mut_ptr().cast(),
                ptr::null_mut(),
            )
        },
        "query GPU capability",
    )?;
    Ok(bytes)
}

fn check(code: i32, operation: &'static str) -> Result<(), DeviceError> {
    if code == 0 {
        return Ok(());
    }
    Err(DeviceError::Call { operation, code })
}
