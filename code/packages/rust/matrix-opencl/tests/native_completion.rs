#![cfg(all(feature = "native-opencl", unix))]

use matrix_opencl::native::{NativeDevice, NativeMulDevice, OpenClLibrary};
use matrix_opencl::{AddDevice, DeviceError, MulDevice};
use std::ffi::OsStr;

fn open(path: &OsStr, platform: usize, gpu: usize) -> NativeDevice {
    unsafe { NativeDevice::from_library(OpenClLibrary::new(path).unwrap(), platform, gpu) }.unwrap()
}

fn negative<T>(result: Result<T, DeviceError>) {
    assert!(matches!(result, Err(DeviceError::Call { code: -14, .. })));
}

#[test]
#[ignore = "requires an explicitly built and selected mock OpenCL driver"]
fn native_command_faults_release_events_and_prevent_stale_results() {
    let path =
        std::env::var_os("OPENCL_MOCK_LIBRARY").expect("supply the absolute path to the test mock");
    assert!(std::path::Path::new(&path).is_absolute());
    let keeper = unsafe { OpenClLibrary::new(&path) }.unwrap();
    let live =
        unsafe { keeper.get::<unsafe extern "C" fn() -> u32>(b"mock_live_events\0") }.unwrap();
    let count = || unsafe { live() };
    {
        let mut device = open(&path, 0, 0);
        let left = device.allocate(4).unwrap();
        let right = device.allocate(4).unwrap();
        let output = device.allocate(4).unwrap();
        device.upload(&left, 0, &2f32.to_le_bytes()).unwrap();
        device.upload(&right, 0, &3f32.to_le_bytes()).unwrap();
        device.add(&left, &right, &output, 1).unwrap();
        let mut words = [0; 4];
        device.download(&output, 0, &mut words).unwrap();
        assert_eq!(f32::from_le_bytes(words), 5.0);
        negative(device.add(&left, &right, &output, 1));
        assert!(matches!(
            device.add(&left, &right, &output, 1),
            Err(DeviceError::Unavailable(_))
        ));
        assert_eq!(count(), 0);
    }
    {
        let mut device = open(&path, 0, 1);
        negative(device.allocate(4));
        assert_eq!(count(), 0);
    }
    {
        let mut device = open(&path, 0, 2);
        let storage = device.allocate(4).unwrap();
        negative(device.upload(&storage, 0, &1f32.to_le_bytes()));
        assert_eq!(count(), 0);
    }
    {
        let mut device = open(&path, 0, 3);
        let storage = device.allocate(4).unwrap();
        negative(device.download(&storage, 0, &mut [0; 4]));
        assert_eq!(count(), 0);
    }
    {
        let mut device = open(&path, 1, 0);
        let storage = device.allocate(4).unwrap();
        let mut words = [3; 4];
        device.download(&storage, 0, &mut words).unwrap();
        assert_eq!(words, [0; 4]);
        assert_eq!(count(), 0);
    }
    {
        let mut device = unsafe {
            NativeMulDevice::from_library(OpenClLibrary::new(&path).unwrap(), 0, 0).unwrap()
        };
        let left = device.allocate(4).unwrap();
        let right = device.allocate(4).unwrap();
        let output = device.allocate(4).unwrap();
        device.upload(&left, 0, &2f32.to_le_bytes()).unwrap();
        device.upload(&right, 0, &3f32.to_le_bytes()).unwrap();
        device.mul(&left, &right, &output, 1).unwrap();
        let mut words = [0; 4];
        device.download(&output, 0, &mut words).unwrap();
        assert_eq!(f32::from_le_bytes(words), 6.0);
        negative(device.mul(&left, &right, &output, 1));
        assert!(matches!(
            device.mul(&left, &right, &output, 1),
            Err(DeviceError::Unavailable(_))
        ));
        assert_eq!(count(), 0);
    }
    let mul_unavailable =
        unsafe { NativeMulDevice::from_library(OpenClLibrary::new(&path).unwrap(), 1, 0) };
    assert!(matches!(
        mul_unavailable,
        Err(DeviceError::Call { code: -46, .. })
    ));
    assert_eq!(count(), 0);
}
