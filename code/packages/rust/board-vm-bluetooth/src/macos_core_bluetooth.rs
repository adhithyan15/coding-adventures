use crate::callback_state::{
    callback_owner, callback_registration_matches, CallbackRegistration, CallbackState,
};
use crate::notification_queue::{NotificationQueue, NotificationQueueLimits};
use crate::{
    BleGattIo, BluetoothOpenError, BluetoothTransportError, MacosCoreBluetoothBleConnector,
    MacosCoreBluetoothBleOpenRequest,
};
use objc_bridge::{
    class_addIvar, class_addMethod, msg, msg_ptr, msg_usize, objc_allocateClassPair, objc_getClass,
    objc_msgSend, objc_registerClassPair, object_getInstanceVariable, object_setInstanceVariable,
    retain, sel, CFRelease, CFStringGetCString, ClassPtr, Id, Sel, K_CF_STRING_ENCODING_UTF8, NIL,
};
use std::ffi::{c_void, CStr, CString};
use std::ptr;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
#[cfg(feature = "macos-no-radio-tests")]
use std::{cell::RefCell, rc::Weak};

#[link(name = "CoreBluetooth", kind = "framework")]
extern "C" {}

#[link(name = "Foundation", kind = "framework")]
extern "C" {}

const CB_MANAGER_STATE_POWERED_ON: isize = 5;
const CB_CHARACTERISTIC_WRITE_WITH_RESPONSE: usize = 0;

#[cfg(target_arch = "x86_64")]
type ObjcBool = std::ffi::c_schar;
#[cfg(target_arch = "aarch64")]
type ObjcBool = bool;

unsafe extern "C" {
    fn pthread_main_np() -> std::ffi::c_int;
}

#[link(name = "objc")]
unsafe extern "C" {
    fn class_getInstanceVariable(class: ClassPtr, name: *const std::ffi::c_char) -> *mut c_void;
    fn ivar_getOffset(ivar: *mut c_void) -> isize;
    fn ivar_getTypeEncoding(ivar: *mut c_void) -> *const std::ffi::c_char;
    fn class_getInstanceSize(class: ClassPtr) -> usize;
    fn class_getInstanceMethod(class: ClassPtr, selector: Sel) -> *mut c_void;
    fn method_getImplementation(method: *mut c_void) -> *const c_void;
    fn method_getTypeEncoding(method: *mut c_void) -> *const std::ffi::c_char;
    fn objc_disposeClassPair(class: ClassPtr);
    fn object_getClass(object: Id) -> ClassPtr;
    fn object_setClass(object: Id, class: ClassPtr) -> ClassPtr;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacosCoreBluetoothTimeouts {
    pub power_on_ms: u64,
    pub connect_ms: u64,
    pub io_ms: u64,
    pub poll_ms: u64,
}

impl MacosCoreBluetoothTimeouts {
    pub const DEFAULT: Self = Self {
        power_on_ms: 5_000,
        connect_ms: 15_000,
        io_ms: 5_000,
        poll_ms: 10,
    };
}

impl Default for MacosCoreBluetoothTimeouts {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MacosCoreBluetoothRuntimeBleConnector {
    timeouts: MacosCoreBluetoothTimeouts,
}

impl MacosCoreBluetoothRuntimeBleConnector {
    pub const fn new() -> Self {
        Self {
            timeouts: MacosCoreBluetoothTimeouts::DEFAULT,
        }
    }

    pub const fn with_timeouts(timeouts: MacosCoreBluetoothTimeouts) -> Self {
        Self { timeouts }
    }

    pub const fn timeouts(&self) -> MacosCoreBluetoothTimeouts {
        self.timeouts
    }
}

impl MacosCoreBluetoothBleConnector for MacosCoreBluetoothRuntimeBleConnector {
    type BleGattLink = MacosCoreBluetoothBleLink;

    fn open_ble_gatt(
        &mut self,
        request: &MacosCoreBluetoothBleOpenRequest,
    ) -> Result<Self::BleGattLink, BluetoothOpenError> {
        MacosCoreBluetoothBleLink::open(request.clone(), self.timeouts)
    }
}

type SharedCoreBluetoothState = CallbackState<CoreBluetoothState>;

pub struct MacosCoreBluetoothBleLink {
    delegate: Id,
    state: Rc<SharedCoreBluetoothState>,
    registration: Option<CallbackRegistration<SharedCoreBluetoothState>>,
}

impl MacosCoreBluetoothBleLink {
    fn open(
        request: MacosCoreBluetoothBleOpenRequest,
        timeouts: MacosCoreBluetoothTimeouts,
    ) -> Result<Self, BluetoothOpenError> {
        if !is_process_main_thread() {
            return Err(BluetoothOpenError::Backend {
                message: "CoreBluetooth BLE GATT requires the process main thread".to_string(),
            });
        }

        let state = Rc::new(CallbackState::new(unsafe {
            CoreBluetoothState::new(request, timeouts)?
        }));
        let registration = CallbackRegistration::new(&state);
        let delegate = match unsafe { create_delegate(registration.as_ptr()) } {
            Ok(delegate) => delegate,
            Err(error) => {
                cleanup_unregistered_state(&state);
                drop(registration);
                return Err(error);
            }
        };
        let manager = match unsafe { create_central_manager(delegate) } {
            Ok(manager) if manager != NIL => manager,
            Ok(_) => {
                unsafe { clear_delegate_state(delegate) };
                cleanup_unregistered_state(&state);
                unsafe { objc_release(delegate) };
                drop(registration);
                return Err(BluetoothOpenError::Backend {
                    message: "CoreBluetooth failed to create a central manager".to_string(),
                });
            }
            Err(error) => {
                unsafe { clear_delegate_state(delegate) };
                cleanup_unregistered_state(&state);
                unsafe { objc_release(delegate) };
                drop(registration);
                return Err(error);
            }
        };
        if state.with_mut(|value| value.manager = manager).is_none() {
            unsafe { clear_delegate_state(delegate) };
            cleanup_unregistered_state(&state);
            unsafe { objc_release(delegate) };
            drop(registration);
            return Err(BluetoothOpenError::Backend {
                message: "CoreBluetooth callback state was already borrowed".to_string(),
            });
        }

        let mut link = Self {
            delegate,
            state,
            registration: Some(registration),
        };

        link.wait_until(
            timeouts.power_on_ms,
            "timed out waiting for CoreBluetooth to power on",
            |state| state.powered_on,
        )?;

        link.state
            .with_mut(|state| state.scanning = true)
            .ok_or_else(|| BluetoothOpenError::Backend {
                message: "CoreBluetooth callback state was already borrowed".to_string(),
            })?;
        let (manager_raw, _) = link
            .state
            .with(|state| (state.manager, state.service_uuid_array))
            .ok_or_else(|| BluetoothOpenError::Backend {
                message: "CoreBluetooth callback state was already borrowed".to_string(),
            })?;
        let manager = unsafe { retain(manager_raw) };
        if !link.current_registration_matches() {
            unsafe { objc_release(manager) };
            return Err(BluetoothOpenError::Backend {
                message: "CoreBluetooth callback state was detached during scan setup".to_string(),
            });
        }
        let service_uuid_array = link
            .state
            .with(|state| state.service_uuid_array)
            .ok_or_else(|| BluetoothOpenError::Backend {
                message: "CoreBluetooth callback state borrow conflict".to_string(),
            })?;
        let service_uuid_array = unsafe { retain(service_uuid_array) };
        if !link.current_registration_matches() {
            unsafe {
                objc_release(service_uuid_array);
                objc_release(manager);
            }
            return Err(BluetoothOpenError::Backend {
                message: "CoreBluetooth callback state was detached during scan setup".to_string(),
            });
        }
        unsafe { send_void_scan(manager, service_uuid_array) };
        unsafe { objc_release(service_uuid_array) };
        unsafe { objc_release(manager) };
        if !link.current_registration_matches() {
            return Err(BluetoothOpenError::Backend {
                message: "CoreBluetooth callback state was detached during scan setup".to_string(),
            });
        }

        link.wait_until(
            timeouts.connect_ms,
            "timed out waiting for CoreBluetooth BLE GATT connection",
            |state| state.ready,
        )?;

        Ok(link)
    }

    fn wait_until<F>(
        &mut self,
        timeout_ms: u64,
        timeout_message: &str,
        ready: F,
    ) -> Result<(), BluetoothOpenError>
    where
        F: Fn(&CoreBluetoothState) -> bool,
    {
        let deadline = Deadline::new(timeout_ms);
        loop {
            if self.state.take_borrow_conflict() {
                return Err(BluetoothOpenError::Backend {
                    message: "CoreBluetooth callback state borrow conflict".to_string(),
                });
            }
            let status = self.state.with_mut(|state| {
                if state.notifications.terminal_error().is_some() {
                    OpenWaitStatus::Overflow
                } else if ready(state) {
                    OpenWaitStatus::Ready
                } else if let Some(message) = state.error_message.take() {
                    OpenWaitStatus::Error(message)
                } else {
                    OpenWaitStatus::Pending
                }
            });
            match status {
                Some(OpenWaitStatus::Overflow) => {
                    return Err(BluetoothOpenError::Backend {
                        message: "CoreBluetooth BLE notification queue exceeded its budget"
                            .to_string(),
                    });
                }
                Some(OpenWaitStatus::Ready) => return Ok(()),
                Some(OpenWaitStatus::Error(message)) => {
                    return Err(BluetoothOpenError::Backend { message });
                }
                Some(OpenWaitStatus::Pending) => {}
                None => {
                    return Err(BluetoothOpenError::Backend {
                        message: "CoreBluetooth callback state borrow conflict".to_string(),
                    });
                }
            }
            if deadline.expired() {
                let target = self.state.with(|state| {
                    (
                        state.request.device.clone(),
                        state.request.service_uuid.clone(),
                    )
                });
                let Some((device, service)) = target else {
                    return Err(BluetoothOpenError::Backend {
                        message: "CoreBluetooth callback state borrow conflict".to_string(),
                    });
                };
                return Err(BluetoothOpenError::Backend {
                    message: format!("{timeout_message} for {device} service {service}"),
                });
            }
            unsafe { pump_run_loop_once(self.poll_ms())? };
            if !self.current_registration_matches() {
                return Err(BluetoothOpenError::Backend {
                    message: "CoreBluetooth callback state was detached during run-loop dispatch"
                        .to_string(),
                });
            }
        }
    }

    fn wait_until_io<F>(
        &mut self,
        _timeout_message: &str,
        ready: F,
    ) -> Result<(), BluetoothTransportError>
    where
        F: Fn(&CoreBluetoothState) -> bool,
    {
        let timeout_ms = self
            .state
            .with(|state| state.timeouts.io_ms)
            .ok_or(BluetoothTransportError::Link)?;
        let deadline = Deadline::new(timeout_ms);
        loop {
            if self.state.take_borrow_conflict() {
                return Err(BluetoothTransportError::Link);
            }
            let status = self.state.with_mut(|state| {
                if let Some(error) = state.notifications.terminal_error() {
                    IoWaitStatus::Terminal(error)
                } else if ready(state) {
                    IoWaitStatus::Ready
                } else if state.error_message.take().is_some() {
                    IoWaitStatus::Link
                } else {
                    IoWaitStatus::Pending
                }
            });
            match status {
                Some(IoWaitStatus::Terminal(error)) => return Err(error),
                Some(IoWaitStatus::Ready) => return Ok(()),
                Some(IoWaitStatus::Link) | None => return Err(BluetoothTransportError::Link),
                Some(IoWaitStatus::Pending) => {}
            }
            if deadline.expired() {
                return Err(BluetoothTransportError::Link);
            }
            unsafe {
                pump_run_loop_once(self.poll_ms())
                    .map_err(|_error| BluetoothTransportError::Link)?;
            }
            if !self.current_registration_matches() {
                return Err(BluetoothTransportError::Link);
            }
        }
    }

    fn poll_ms(&self) -> u64 {
        self.state.with(|state| state.timeouts.poll_ms).unwrap_or(1)
    }

    fn current_registration_matches(&self) -> bool {
        unsafe { registration_matches(self.delegate, &self.state) }
    }
}

enum OpenWaitStatus {
    Ready,
    Pending,
    Overflow,
    Error(String),
}

enum IoWaitStatus {
    Ready,
    Pending,
    Terminal(BluetoothTransportError),
    Link,
}

impl BleGattIo for MacosCoreBluetoothBleLink {
    fn write_characteristic(
        &mut self,
        characteristic_uuid: &str,
        bytes: &[u8],
    ) -> Result<(), BluetoothTransportError> {
        let request_and_handles = self
            .state
            .with(|state| {
                (
                    state.notifications.terminal_error(),
                    characteristic_uuid
                        .eq_ignore_ascii_case(&state.request.write_characteristic_uuid),
                    state.peripheral,
                    state.write_characteristic,
                )
            })
            .ok_or(BluetoothTransportError::Link)?;
        if let Some(error) = request_and_handles.0 {
            return Err(error);
        }
        if !request_and_handles.1 || request_and_handles.2 == NIL || request_and_handles.3 == NIL {
            return Err(BluetoothTransportError::Link);
        }

        let peripheral = unsafe { retain(request_and_handles.2) };
        if !self.current_registration_matches() {
            unsafe { objc_release(peripheral) };
            return Err(BluetoothTransportError::Link);
        }
        let characteristic_raw = self
            .state
            .with(|state| state.write_characteristic)
            .ok_or(BluetoothTransportError::Link)?;
        let characteristic = unsafe { retain(characteristic_raw) };
        let data = match unsafe { ns_data_with_bytes(bytes) } {
            Ok(data) => data,
            Err(error) => {
                unsafe {
                    objc_release(characteristic);
                    objc_release(peripheral);
                }
                return Err(error);
            }
        };
        if !self.current_registration_matches() {
            unsafe {
                objc_release(data);
                objc_release(characteristic);
                objc_release(peripheral);
            }
            return Err(BluetoothTransportError::Link);
        }
        self.state
            .with_mut(|state| state.pending_write = true)
            .ok_or(BluetoothTransportError::Link)?;
        unsafe {
            send_void_write_value(peripheral, data, characteristic);
            objc_release(data);
            objc_release(characteristic);
            objc_release(peripheral);
        }
        if !self.current_registration_matches() {
            return Err(BluetoothTransportError::Link);
        }

        self.wait_until_io(
            "timed out waiting for CoreBluetooth characteristic write",
            |state| !state.pending_write,
        )
    }

    fn read_notification(
        &mut self,
        characteristic_uuid: &str,
        out: &mut [u8],
    ) -> Result<usize, BluetoothTransportError> {
        let (terminal, matches_uuid) = self
            .state
            .with(|state| {
                (
                    state.notifications.terminal_error(),
                    characteristic_uuid
                        .eq_ignore_ascii_case(&state.request.notify_characteristic_uuid),
                )
            })
            .ok_or(BluetoothTransportError::Link)?;
        if let Some(error) = terminal {
            return Err(error);
        }
        if !matches_uuid {
            return Err(BluetoothTransportError::Link);
        }

        self.wait_until_io(
            "timed out waiting for CoreBluetooth notification",
            |state| state.notifications.has_items(),
        )?;

        let notification = self
            .state
            .with_mut(|state| state.notifications.pop_front())
            .ok_or(BluetoothTransportError::Link)?
            .ok_or(BluetoothTransportError::Link)?;
        if notification.len() > out.len() {
            return Err(BluetoothTransportError::FrameTooLarge);
        }

        out[..notification.len()].copy_from_slice(&notification);
        Ok(notification.len())
    }
}

impl Drop for MacosCoreBluetoothBleLink {
    fn drop(&mut self) {
        unsafe { clear_delegate_state(self.delegate) };
        if let Some(objects) = self.state.with_mut(CoreBluetoothState::take_native_objects) {
            unsafe { release_core_bluetooth_objects(objects) };
        }
        if self.delegate != NIL {
            unsafe { objc_release(self.delegate) };
            self.delegate = NIL;
        }
        drop(self.registration.take());
    }
}

struct CoreBluetoothState {
    request: MacosCoreBluetoothBleOpenRequest,
    timeouts: MacosCoreBluetoothTimeouts,
    manager: Id,
    peripheral: Id,
    service: Id,
    write_characteristic: Id,
    notify_characteristic: Id,
    service_uuid: Id,
    write_uuid: Id,
    notify_uuid: Id,
    service_uuid_array: Id,
    characteristic_uuid_array: Id,
    powered_on: bool,
    scanning: bool,
    ready: bool,
    pending_write: bool,
    notifications: NotificationQueue,
    error_message: Option<String>,
}

#[derive(Default)]
struct CoreBluetoothObjects {
    manager: Id,
    scanning: bool,
    peripheral: Id,
    service: Id,
    write_characteristic: Id,
    notify_characteristic: Id,
    service_uuid: Id,
    write_uuid: Id,
    notify_uuid: Id,
    service_uuid_array: Id,
    characteristic_uuid_array: Id,
}

impl CoreBluetoothState {
    unsafe fn new(
        request: MacosCoreBluetoothBleOpenRequest,
        timeouts: MacosCoreBluetoothTimeouts,
    ) -> Result<Self, BluetoothOpenError> {
        let service_uuid = core_bluetooth_uuid(&request.service_uuid)?;
        let write_uuid = match core_bluetooth_uuid(&request.write_characteristic_uuid) {
            Ok(uuid) => uuid,
            Err(error) => {
                objc_release(service_uuid);
                return Err(error);
            }
        };
        let notify_uuid = match core_bluetooth_uuid(&request.notify_characteristic_uuid) {
            Ok(uuid) => uuid,
            Err(error) => {
                objc_release(write_uuid);
                objc_release(service_uuid);
                return Err(error);
            }
        };
        let service_uuid_array = match ns_array_with_objects(&[service_uuid]) {
            Ok(array) => array,
            Err(error) => {
                objc_release(notify_uuid);
                objc_release(write_uuid);
                objc_release(service_uuid);
                return Err(error);
            }
        };
        let characteristic_uuid_array = match ns_array_with_objects(&[write_uuid, notify_uuid]) {
            Ok(array) => array,
            Err(error) => {
                objc_release(service_uuid_array);
                objc_release(notify_uuid);
                objc_release(write_uuid);
                objc_release(service_uuid);
                return Err(error);
            }
        };

        Ok(Self {
            request,
            timeouts,
            manager: NIL,
            peripheral: NIL,
            service: NIL,
            write_characteristic: NIL,
            notify_characteristic: NIL,
            service_uuid,
            write_uuid,
            notify_uuid,
            service_uuid_array,
            characteristic_uuid_array,
            powered_on: false,
            scanning: false,
            ready: false,
            pending_write: false,
            notifications: NotificationQueue::new(NotificationQueueLimits::PRODUCTION),
            error_message: None,
        })
    }

    fn take_native_objects(&mut self) -> CoreBluetoothObjects {
        self.notifications.invalidate();
        CoreBluetoothObjects {
            manager: std::mem::replace(&mut self.manager, NIL),
            scanning: std::mem::replace(&mut self.scanning, false),
            peripheral: std::mem::replace(&mut self.peripheral, NIL),
            service: std::mem::replace(&mut self.service, NIL),
            write_characteristic: std::mem::replace(&mut self.write_characteristic, NIL),
            notify_characteristic: std::mem::replace(&mut self.notify_characteristic, NIL),
            service_uuid: std::mem::replace(&mut self.service_uuid, NIL),
            write_uuid: std::mem::replace(&mut self.write_uuid, NIL),
            notify_uuid: std::mem::replace(&mut self.notify_uuid, NIL),
            service_uuid_array: std::mem::replace(&mut self.service_uuid_array, NIL),
            characteristic_uuid_array: std::mem::replace(&mut self.characteristic_uuid_array, NIL),
        }
    }

    fn set_error(&mut self, message: String) {
        if self.error_message.is_none() {
            self.error_message = Some(message);
        }
    }
}

unsafe fn release_core_bluetooth_objects(objects: CoreBluetoothObjects) {
    if objects.manager != NIL {
        if objects.scanning {
            send_void0(objects.manager, "stopScan");
        }
        if objects.peripheral != NIL {
            send_void_id(objects.peripheral, "setDelegate:", NIL);
            send_void_id(
                objects.manager,
                "cancelPeripheralConnection:",
                objects.peripheral,
            );
        }
        objc_release(objects.manager);
    }
    for object in [
        objects.peripheral,
        objects.service,
        objects.write_characteristic,
        objects.notify_characteristic,
        objects.service_uuid,
        objects.write_uuid,
        objects.notify_uuid,
        objects.service_uuid_array,
        objects.characteristic_uuid_array,
    ] {
        objc_release(object);
    }
}

fn cleanup_unregistered_state(state: &Rc<SharedCoreBluetoothState>) {
    if let Some(objects) = state.with_mut(CoreBluetoothState::take_native_objects) {
        unsafe { release_core_bluetooth_objects(objects) };
    }
}

struct Deadline {
    started: Instant,
    timeout: Duration,
}

impl Deadline {
    fn new(timeout_ms: u64) -> Self {
        Self {
            started: Instant::now(),
            timeout: Duration::from_millis(timeout_ms),
        }
    }

    fn expired(&self) -> bool {
        self.started.elapsed() >= self.timeout
    }
}

unsafe fn create_central_manager(delegate: Id) -> Result<Id, BluetoothOpenError> {
    let cls = objc_class("CBCentralManager")? as Id;
    Ok(msg!(
        msg!(cls, "alloc"),
        "initWithDelegate:queue:options:",
        delegate,
        NIL,
        NIL
    ))
}

unsafe fn create_delegate(
    state: *const SharedCoreBluetoothState,
) -> Result<Id, BluetoothOpenError> {
    let class = ensure_delegate_class()?;
    let delegate = msg!(class as Id, "new");
    if delegate == NIL {
        return Err(BluetoothOpenError::Backend {
            message: "failed to allocate CoreBluetooth delegate".to_string(),
        });
    }
    let name = c_string("_state");
    object_setInstanceVariable(delegate, name.as_ptr(), state.cast_mut().cast());
    Ok(delegate)
}

unsafe fn ensure_delegate_class() -> Result<ClassPtr, BluetoothOpenError> {
    static CLASS: OnceLock<usize> = OnceLock::new();
    let class_name = c_string("BoardVmCoreBluetoothBleDelegate_BVMS53_v1");
    let existing = objc_getClass(class_name.as_ptr());
    if !existing.is_null() {
        if let Some(ours) = CLASS.get() {
            if *ours != existing as usize {
                return Err(BluetoothOpenError::Backend {
                    message: "CoreBluetooth delegate class registration changed".to_string(),
                });
            }
        }
        verify_delegate_class(existing)?;
        let _ = CLASS.set(existing as usize);
        return Ok(existing);
    }

    let superclass = objc_class("NSObject")?;
    let cls = objc_allocateClassPair(superclass, class_name.as_ptr(), 0);
    if cls.is_null() {
        return Err(BluetoothOpenError::Backend {
            message: "failed to allocate CoreBluetooth delegate class".to_string(),
        });
    }

    let ivar_name = c_string("_state");
    if !class_addIvar(
        cls,
        ivar_name.as_ptr(),
        std::mem::size_of::<*const SharedCoreBluetoothState>(),
        std::mem::align_of::<*const SharedCoreBluetoothState>().trailing_zeros() as u8,
        c_string("^v").as_ptr(),
    ) {
        objc_disposeClassPair(cls);
        return Err(BluetoothOpenError::Backend {
            message: "failed to add CoreBluetooth delegate state ivar".to_string(),
        });
    }

    for (selector, implementation, encoding) in delegate_methods() {
        if let Err(error) = add_method(cls, selector, implementation, encoding) {
            objc_disposeClassPair(cls);
            return Err(error);
        }
    }

    objc_registerClassPair(cls);
    let _ = CLASS.set(cls as usize);
    Ok(cls)
}

unsafe fn verify_delegate_class(class: ClassPtr) -> Result<(), BluetoothOpenError> {
    let name = c_string("_state");
    let ivar = class_getInstanceVariable(class, name.as_ptr());
    let offset = if ivar.is_null() {
        -1
    } else {
        ivar_getOffset(ivar)
    };
    if ivar.is_null()
        || offset < 0
        || !(offset as usize)
            .is_multiple_of(std::mem::align_of::<*const SharedCoreBluetoothState>())
        || class_getInstanceSize(class)
            < offset as usize + std::mem::size_of::<*const SharedCoreBluetoothState>()
        || CStr::from_ptr(ivar_getTypeEncoding(ivar)).to_bytes() != b"^v"
    {
        return Err(BluetoothOpenError::Backend {
            message: "incompatible CoreBluetooth delegate state ivar".to_string(),
        });
    }
    for (selector, implementation, encoding) in delegate_methods() {
        let method = class_getInstanceMethod(class, sel(selector));
        if method.is_null()
            || method_getImplementation(method) != implementation
            || CStr::from_ptr(method_getTypeEncoding(method)).to_bytes() != encoding.as_bytes()
        {
            return Err(BluetoothOpenError::Backend {
                message: format!("incompatible CoreBluetooth delegate method {selector}"),
            });
        }
    }
    Ok(())
}

fn delegate_methods() -> [(&'static str, *const c_void, &'static str); 9] {
    [
        (
            "centralManagerDidUpdateState:",
            central_manager_did_update_state as *const c_void,
            "v@:@",
        ),
        (
            "centralManager:didDiscoverPeripheral:advertisementData:RSSI:",
            central_manager_did_discover_peripheral as *const c_void,
            "v@:@@@@",
        ),
        (
            "centralManager:didConnectPeripheral:",
            central_manager_did_connect_peripheral as *const c_void,
            "v@:@@",
        ),
        (
            "centralManager:didFailToConnectPeripheral:error:",
            central_manager_did_fail_to_connect_peripheral as *const c_void,
            "v@:@@@",
        ),
        (
            "centralManager:didDisconnectPeripheral:error:",
            central_manager_did_disconnect_peripheral as *const c_void,
            "v@:@@@",
        ),
        (
            "peripheral:didDiscoverServices:",
            peripheral_did_discover_services as *const c_void,
            "v@:@@",
        ),
        (
            "peripheral:didDiscoverCharacteristicsForService:error:",
            peripheral_did_discover_characteristics as *const c_void,
            "v@:@@@",
        ),
        (
            "peripheral:didUpdateValueForCharacteristic:error:",
            peripheral_did_update_value as *const c_void,
            "v@:@@@",
        ),
        (
            "peripheral:didWriteValueForCharacteristic:error:",
            peripheral_did_write_value as *const c_void,
            "v@:@@@",
        ),
    ]
}

unsafe fn add_method(
    cls: ClassPtr,
    selector: &str,
    implementation: *const c_void,
    types: &str,
) -> Result<(), BluetoothOpenError> {
    if class_addMethod(cls, sel(selector), implementation, c_string(types).as_ptr()) {
        Ok(())
    } else {
        Err(BluetoothOpenError::Backend {
            message: format!("failed to add CoreBluetooth delegate method {selector}"),
        })
    }
}

struct CallbackLease {
    receiver: Id,
    state: Rc<SharedCoreBluetoothState>,
}

impl CallbackLease {
    unsafe fn acquire(receiver: Id) -> Option<Self> {
        if !is_process_main_thread() || receiver == NIL {
            return None;
        }
        let retained = retain(receiver);
        if retained == NIL {
            return None;
        }
        let pointer = registered_state(retained);
        let Some(state) = callback_owner(pointer.cast::<SharedCoreBluetoothState>()) else {
            objc_release(retained);
            return None;
        };
        Some(Self {
            receiver: retained,
            state,
        })
    }

    unsafe fn still_registered(&self) -> bool {
        registration_matches(self.receiver, &self.state)
    }
}

impl Drop for CallbackLease {
    fn drop(&mut self) {
        unsafe { objc_release(self.receiver) };
    }
}

fn set_callback_error(state: &SharedCoreBluetoothState, message: String) {
    let _ = state.with_mut(|value| value.set_error(message));
}

extern "C" fn central_manager_did_update_state(this: Id, _cmd: Sel, central: Id) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        let manager_state = send_manager_state(central);
        if !lease.still_registered() {
            return;
        }
        if manager_state == CB_MANAGER_STATE_POWERED_ON {
            let _ = lease.state.with_mut(|state| state.powered_on = true);
        } else if matches!(manager_state, 2..=4) {
            let device = lease.state.with(|state| state.request.device.clone());
            if let Some(device) = device {
                if lease.still_registered() {
                    set_callback_error(
                        &lease.state,
                        format!(
                            "CoreBluetooth manager is {} for {}",
                            manager_state_name(manager_state),
                            device
                        ),
                    );
                }
            }
        }
    }
}

extern "C" fn central_manager_did_discover_peripheral(
    this: Id,
    _cmd: Sel,
    central: Id,
    peripheral: Id,
    _advertisement_data: Id,
    _rssi: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if !lease
            .state
            .with(|state| state.peripheral == NIL)
            .unwrap_or(false)
        {
            return;
        }
        let retained_peripheral = retain(peripheral);
        if retained_peripheral == NIL || !lease.still_registered() {
            objc_release(retained_peripheral);
            return;
        }
        if !lease
            .state
            .with_mut(|state| {
                if state.peripheral == NIL {
                    state.peripheral = retained_peripheral;
                    state.scanning = false;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false)
        {
            objc_release(retained_peripheral);
            return;
        }
        send_void0(central, "stopScan");
        if !lease.still_registered() {
            return;
        }
        let callback_peripheral = retain(retained_peripheral);
        if !lease.still_registered() {
            objc_release(callback_peripheral);
            return;
        }
        send_void_id(callback_peripheral, "setDelegate:", this);
        if !lease.still_registered() {
            objc_release(callback_peripheral);
            return;
        }
        send_void_connect(central, callback_peripheral);
        objc_release(callback_peripheral);
    }
}

extern "C" fn central_manager_did_connect_peripheral(
    this: Id,
    _cmd: Sel,
    _central: Id,
    peripheral: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        let array = lease
            .state
            .with(|state| state.service_uuid_array)
            .unwrap_or(NIL);
        let array = retain(array);
        if array == NIL {
            return;
        }
        if lease.still_registered() {
            send_void_id(peripheral, "discoverServices:", array);
        }
        objc_release(array);
    }
}

extern "C" fn central_manager_did_fail_to_connect_peripheral(
    this: Id,
    _cmd: Sel,
    _central: Id,
    _peripheral: Id,
    error: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        let device = lease.state.with(|state| state.request.device.clone());
        let description = error_description(error);
        if lease.still_registered() {
            if let Some(device) = device {
                set_callback_error(
                    &lease.state,
                    format!("CoreBluetooth failed to connect to {device}: {description}"),
                );
            }
        }
    }
}

extern "C" fn central_manager_did_disconnect_peripheral(
    this: Id,
    _cmd: Sel,
    _central: Id,
    _peripheral: Id,
    error: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if error != NIL {
            let device = lease.state.with(|state| state.request.device.clone());
            let description = error_description(error);
            if lease.still_registered() {
                if let Some(device) = device {
                    set_callback_error(
                        &lease.state,
                        format!("CoreBluetooth disconnected from {device}: {description}"),
                    );
                }
            }
        }
    }
}

extern "C" fn peripheral_did_discover_services(this: Id, _cmd: Sel, peripheral: Id, error: Id) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if error != NIL {
            let device = lease.state.with(|state| state.request.device.clone());
            let description = error_description(error);
            if lease.still_registered() {
                if let Some(device) = device {
                    set_callback_error(&lease.state, format!("CoreBluetooth failed to discover BLE services on {device}: {description}"));
                }
            }
            return;
        }
        let services_raw = msg!(peripheral, "services");
        if !lease.still_registered() {
            return;
        }
        let services = retain(services_raw);
        if !lease.still_registered() {
            objc_release(services);
            return;
        }
        let query = lease.state.with(|state| {
            (
                state.request.service_uuid.clone(),
                state.request.device.clone(),
            )
        });
        let Some((service_uuid, device)) = query else {
            objc_release(services);
            return;
        };
        let Some(service) = find_uuid_object(services, &service_uuid) else {
            objc_release(services);
            if lease.still_registered() {
                set_callback_error(
                    &lease.state,
                    format!("CoreBluetooth did not find service {service_uuid} on {device}"),
                );
            }
            return;
        };
        let retained_service = retain(service);
        objc_release(services);
        if !lease.still_registered() {
            objc_release(retained_service);
            return;
        }
        let array = lease
            .state
            .with(|state| state.characteristic_uuid_array)
            .unwrap_or(NIL);
        let array = retain(array);
        if !lease.still_registered() {
            objc_release(retained_service);
            objc_release(array);
            return;
        }
        let old = lease
            .state
            .with_mut(|state| std::mem::replace(&mut state.service, retained_service));
        let Some(old) = old else {
            objc_release(retained_service);
            objc_release(array);
            return;
        };
        if array == NIL {
            objc_release(old);
            objc_release(retained_service);
            return;
        }
        let callback_service = retain(retained_service);
        if !lease.still_registered() {
            objc_release(old);
            objc_release(callback_service);
            objc_release(array);
            return;
        }
        objc_release(old);
        if lease.still_registered() {
            send_void_discover_characteristics(peripheral, array, callback_service);
        }
        objc_release(callback_service);
        objc_release(array);
    }
}

extern "C" fn peripheral_did_discover_characteristics(
    this: Id,
    _cmd: Sel,
    peripheral: Id,
    service: Id,
    error: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if error != NIL {
            let device = lease.state.with(|state| state.request.device.clone());
            let description = error_description(error);
            if lease.still_registered() {
                if let Some(device) = device {
                    set_callback_error(&lease.state, format!("CoreBluetooth failed to discover BLE characteristics on {device}: {description}"));
                }
            }
            return;
        }

        let characteristics_raw = msg!(service, "characteristics");
        if !lease.still_registered() {
            return;
        }
        let characteristics = retain(characteristics_raw);
        if characteristics == NIL || !lease.still_registered() {
            objc_release(characteristics);
            return;
        }
        let count = msg_usize!(characteristics, "count");
        if !lease.still_registered() {
            objc_release(characteristics);
            return;
        }
        let (write_uuid, notify_uuid, device, write_text, notify_text) =
            match lease.state.with(|state| {
                (
                    state.request.write_characteristic_uuid.clone(),
                    state.request.notify_characteristic_uuid.clone(),
                    state.request.device.clone(),
                    state.request.write_characteristic_uuid.clone(),
                    state.request.notify_characteristic_uuid.clone(),
                )
            }) {
                Some(value) => value,
                None => {
                    objc_release(characteristics);
                    return;
                }
            };
        let (mut found_write, mut found_notify) = (NIL, NIL);
        for index in 0..count {
            let characteristic = msg!(characteristics, "objectAtIndex:", index);
            if !lease.still_registered() {
                break;
            }
            let uuid = msg!(characteristic, "UUID");
            if !lease.still_registered() {
                break;
            }
            if found_write == NIL && uuid_matches(uuid, &write_uuid) {
                found_write = retain(characteristic);
            }
            if !lease.still_registered() {
                break;
            }
            if found_notify == NIL && uuid_matches(uuid, &notify_uuid) {
                found_notify = retain(characteristic);
            }
            if !lease.still_registered() {
                break;
            }
        }
        objc_release(characteristics);
        if !lease.still_registered() {
            objc_release(found_write);
            objc_release(found_notify);
            return;
        }
        if found_write == NIL {
            set_callback_error(
                &lease.state,
                format!("CoreBluetooth did not find write characteristic {write_text} on {device}"),
            );
            return;
        }
        if found_notify == NIL {
            objc_release(found_write);
            set_callback_error(
                &lease.state,
                format!(
                    "CoreBluetooth did not find notify characteristic {notify_text} on {device}"
                ),
            );
            return;
        }
        let selected_notify = retain(found_notify);
        if selected_notify == NIL || !lease.still_registered() {
            objc_release(found_write);
            objc_release(found_notify);
            objc_release(selected_notify);
            return;
        }
        let old = lease.state.with_mut(|state| {
            (
                std::mem::replace(&mut state.write_characteristic, found_write),
                std::mem::replace(&mut state.notify_characteristic, found_notify),
            )
        });
        let Some((old_write, old_notify)) = old else {
            objc_release(found_write);
            objc_release(found_notify);
            objc_release(selected_notify);
            return;
        };
        objc_release(old_write);
        objc_release(old_notify);
        if lease.still_registered() {
            send_void_bool_id(
                peripheral,
                "setNotifyValue:forCharacteristic:",
                true,
                selected_notify,
            );
        }
        objc_release(selected_notify);
        if lease.still_registered() {
            let _ = lease.state.with_mut(|state| state.ready = true);
        }
    }
}

extern "C" fn peripheral_did_update_value(
    this: Id,
    _cmd: Sel,
    peripheral: Id,
    characteristic: Id,
    error: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if !lease
            .state
            .with(|state| {
                state.peripheral != NIL
                    && state.notify_characteristic != NIL
                    && peripheral == state.peripheral
                    && characteristic == state.notify_characteristic
            })
            .unwrap_or(false)
        {
            return;
        }
        if lease
            .state
            .with(|state| state.notifications.terminal_error().is_some())
            .unwrap_or(true)
        {
            return;
        }
        if error != NIL {
            let device = lease.state.with(|state| state.request.device.clone());
            let description = error_description(error);
            if lease.still_registered() {
                if let Some(device) = device {
                    set_callback_error(&lease.state, format!("CoreBluetooth failed to read BLE notification from {device}: {description}"));
                }
            }
            return;
        }
        let data = msg!(characteristic, "value");
        if !lease.still_registered() || data == NIL {
            return;
        }
        let data = retain(data);
        if data == NIL || !lease.still_registered() {
            objc_release(data);
            return;
        }
        let len = msg_usize!(data, "length");
        if !lease.still_registered() {
            objc_release(data);
            return;
        }
        if !lease
            .state
            .with(|state| {
                state.peripheral == peripheral
                    && state.notify_characteristic == characteristic
                    && state.notifications.terminal_error().is_none()
            })
            .unwrap_or(false)
        {
            objc_release(data);
            return;
        }
        let reservation = lease
            .state
            .with_mut(|state| state.notifications.reserve(len))
            .and_then(Result::ok);
        let Some(reservation) = reservation else {
            objc_release(data);
            return;
        };
        if len == 0 {
            let _ = lease
                .state
                .with_mut(|state| state.notifications.commit(reservation, Vec::new()));
            objc_release(data);
            return;
        }
        if !lease.still_registered()
            || !lease
                .state
                .with(|state| state.notifications.is_reserved(reservation))
                .unwrap_or(false)
        {
            objc_release(data);
            return;
        }
        let bytes = msg_ptr!(data, "bytes") as *const u8;
        if !lease.still_registered() {
            objc_release(data);
            return;
        }
        if !lease
            .state
            .with(|state| state.notifications.is_reserved(reservation))
            .unwrap_or(false)
        {
            objc_release(data);
            return;
        }
        if bytes.is_null() {
            let _ = lease
                .state
                .with_mut(|state| state.notifications.cancel(reservation));
            objc_release(data);
            return;
        }
        if !lease
            .state
            .with(|state| state.notifications.is_reserved(reservation))
            .unwrap_or(false)
        {
            objc_release(data);
            return;
        }
        let copy = std::slice::from_raw_parts(bytes, len).to_vec();
        let _ = lease
            .state
            .with_mut(|state| state.notifications.commit(reservation, copy));
        objc_release(data);
    }
}

extern "C" fn peripheral_did_write_value(
    this: Id,
    _cmd: Sel,
    _peripheral: Id,
    _characteristic: Id,
    error: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if error != NIL {
            let device = lease.state.with(|state| state.request.device.clone());
            let description = error_description(error);
            if lease.still_registered() {
                if let Some(device) = device {
                    set_callback_error(&lease.state, format!("CoreBluetooth failed to write BLE characteristic on {device}: {description}"));
                }
            }
        }
        if lease.still_registered() {
            let _ = lease.state.with_mut(|state| state.pending_write = false);
        }
    }
}

unsafe fn registered_state(this: Id) -> *mut c_void {
    let name = c_string("_state");
    let mut pointer: *mut c_void = ptr::null_mut();
    object_getInstanceVariable(this, name.as_ptr(), &mut pointer);
    pointer
}

unsafe fn registration_matches(this: Id, owner: &Rc<SharedCoreBluetoothState>) -> bool {
    is_process_main_thread()
        && callback_registration_matches(
            registered_state(this).cast::<SharedCoreBluetoothState>(),
            owner,
        )
}

fn is_process_main_thread() -> bool {
    unsafe { pthread_main_np() != 0 }
}

unsafe fn clear_delegate_state(this: Id) {
    if this == NIL {
        return;
    }
    let name = c_string("_state");
    object_setInstanceVariable(this, name.as_ptr(), ptr::null_mut());
}

unsafe fn core_bluetooth_uuid(uuid_string: &str) -> Result<Id, BluetoothOpenError> {
    let class = objc_class("CBUUID")? as Id;
    let string = objc_bridge::cfstring(uuid_string);
    let uuid = msg!(class, "UUIDWithString:", string);
    CFRelease(string);
    if uuid == NIL {
        return Err(BluetoothOpenError::Backend {
            message: format!("CoreBluetooth rejected UUID {uuid_string}"),
        });
    }
    Ok(retain(uuid))
}

unsafe fn ns_array_with_objects(objects: &[Id]) -> Result<Id, BluetoothOpenError> {
    let class = objc_class("NSArray")? as Id;
    let send: unsafe extern "C" fn(Id, Sel, *const Id, usize) -> Id =
        std::mem::transmute(objc_msgSend as *const ());
    let array = send(
        class,
        sel("arrayWithObjects:count:"),
        objects.as_ptr(),
        objects.len(),
    );
    if array == NIL {
        return Err(BluetoothOpenError::Backend {
            message: "failed to allocate CoreBluetooth UUID array".to_string(),
        });
    }
    Ok(retain(array))
}

unsafe fn ns_data_with_bytes(bytes: &[u8]) -> Result<Id, BluetoothTransportError> {
    let class = objc_class("NSData").map_err(|_error| BluetoothTransportError::Link)? as Id;
    let send: unsafe extern "C" fn(Id, Sel, *const c_void, usize) -> Id =
        std::mem::transmute(objc_msgSend as *const ());
    let data = send(
        class,
        sel("dataWithBytes:length:"),
        bytes.as_ptr().cast(),
        bytes.len(),
    );
    if data == NIL {
        return Err(BluetoothTransportError::Link);
    }
    Ok(retain(data))
}

unsafe fn find_uuid_object(objects: Id, wanted_uuid: &str) -> Option<Id> {
    if objects == NIL {
        return None;
    }
    for index in 0..msg_usize!(objects, "count") {
        let object = msg!(objects, "objectAtIndex:", index);
        let uuid = msg!(object, "UUID");
        if uuid_matches(uuid, wanted_uuid) {
            return Some(object);
        }
    }
    None
}

unsafe fn uuid_matches(uuid: Id, wanted_uuid: &str) -> bool {
    uuid_string(uuid)
        .map(|uuid| uuid.eq_ignore_ascii_case(wanted_uuid))
        .unwrap_or(false)
}

unsafe fn uuid_string(uuid: Id) -> Option<String> {
    if uuid == NIL {
        return None;
    }
    ns_string_to_string(msg!(uuid, "UUIDString"))
}

unsafe fn ns_string_to_string(string: Id) -> Option<String> {
    if string == NIL {
        return None;
    }
    let mut buffer = vec![0u8; 4096];
    if !CFStringGetCString(
        string.cast(),
        buffer.as_mut_ptr().cast(),
        buffer.len() as i64,
        K_CF_STRING_ENCODING_UTF8,
    ) {
        return None;
    }
    let nul = buffer
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(buffer.len());
    String::from_utf8(buffer[..nul].to_vec()).ok()
}

unsafe fn error_description(error: Id) -> String {
    if error == NIL {
        return "no error details".to_string();
    }
    let description = msg!(error, "localizedDescription");
    ns_string_to_string(description).unwrap_or_else(|| "unreadable CoreBluetooth error".to_string())
}

unsafe fn pump_run_loop_once(poll_ms: u64) -> Result<(), BluetoothOpenError> {
    let run_loop = msg!(objc_class("NSRunLoop")? as Id, "currentRunLoop");
    let mode = objc_bridge::cfstring("NSDefaultRunLoopMode");
    let date = msg!(
        objc_class("NSDate")? as Id,
        "dateWithTimeIntervalSinceNow:",
        poll_ms as f64 / 1_000.0
    );
    let send: unsafe extern "C" fn(Id, Sel, Id, Id) -> ObjcBool =
        std::mem::transmute(objc_msgSend as *const ());
    let ran = send(run_loop, sel("runMode:beforeDate:"), mode, date);
    let _ran = objc_bool_to_rust(ran);
    CFRelease(mode);
    Ok(())
}

unsafe fn objc_class(name: &str) -> Result<ClassPtr, BluetoothOpenError> {
    let name = c_string(name);
    let class = objc_getClass(name.as_ptr());
    if class.is_null() {
        Err(BluetoothOpenError::Backend {
            message: format!(
                "Objective-C class {} is unavailable",
                name.to_string_lossy()
            ),
        })
    } else {
        Ok(class)
    }
}

unsafe fn objc_release(object: Id) {
    if object != NIL {
        let send: unsafe extern "C" fn(Id, Sel) = std::mem::transmute(objc_msgSend as *const ());
        send(object, sel("release"));
    }
}

unsafe fn send_void0(receiver: Id, selector: &str) {
    let send: unsafe extern "C" fn(Id, Sel) = std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel(selector));
}

unsafe fn send_manager_state(receiver: Id) -> isize {
    let send: unsafe extern "C" fn(Id, Sel) -> isize =
        std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel("state"))
}

unsafe fn send_void_id(receiver: Id, selector: &str, value: Id) {
    let send: unsafe extern "C" fn(Id, Sel, Id) = std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel(selector), value);
}

unsafe fn send_void_connect(receiver: Id, peripheral: Id) {
    let send: unsafe extern "C" fn(Id, Sel, Id, Id) =
        std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel("connectPeripheral:options:"), peripheral, NIL);
}

unsafe fn send_void_scan(receiver: Id, services: Id) {
    let send: unsafe extern "C" fn(Id, Sel, Id, Id) =
        std::mem::transmute(objc_msgSend as *const ());
    send(
        receiver,
        sel("scanForPeripheralsWithServices:options:"),
        services,
        NIL,
    );
}

unsafe fn send_void_discover_characteristics(receiver: Id, array: Id, service: Id) {
    let send: unsafe extern "C" fn(Id, Sel, Id, Id) =
        std::mem::transmute(objc_msgSend as *const ());
    send(
        receiver,
        sel("discoverCharacteristics:forService:"),
        array,
        service,
    );
}

unsafe fn send_void_bool_id(receiver: Id, selector: &str, value: bool, object: Id) {
    let send: unsafe extern "C" fn(Id, Sel, ObjcBool, Id) =
        std::mem::transmute(objc_msgSend as *const ());
    let value: ObjcBool = objc_bool(value);
    send(receiver, sel(selector), value, object);
}

#[cfg(target_arch = "x86_64")]
fn objc_bool(value: bool) -> ObjcBool {
    if value {
        1
    } else {
        0
    }
}

#[cfg(target_arch = "x86_64")]
fn objc_bool_to_rust(value: ObjcBool) -> bool {
    value != 0
}

#[cfg(target_arch = "aarch64")]
fn objc_bool(value: bool) -> ObjcBool {
    value
}

#[cfg(target_arch = "aarch64")]
fn objc_bool_to_rust(value: ObjcBool) -> bool {
    value
}

unsafe fn send_void_write_value(receiver: Id, data: Id, characteristic: Id) {
    let send: unsafe extern "C" fn(Id, Sel, Id, Id, isize) =
        std::mem::transmute(objc_msgSend as *const ());
    send(
        receiver,
        sel("writeValue:forCharacteristic:type:"),
        data,
        characteristic,
        CB_CHARACTERISTIC_WRITE_WITH_RESPONSE as isize,
    );
}

fn manager_state_name(state: isize) -> &'static str {
    match state {
        0 => "unknown",
        1 => "resetting",
        2 => "unsupported",
        3 => "unauthorized",
        4 => "powered off",
        5 => "powered on",
        _ => "unrecognized",
    }
}

#[cfg(feature = "macos-no-radio-tests")]
pub fn run_no_radio_tests() -> Result<(), String> {
    unsafe {
        let _pool = AutoreleasePool::new()?;
        let request = MacosCoreBluetoothBleOpenRequest {
            device: "synthetic-test-device".to_string(),
            service_uuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            write_characteristic_uuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            notify_characteristic_uuid: "6e400003-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
        };
        let delegate_class = ensure_delegate_class()
            .map_err(|error| format!("delegate class setup failed: {error:?}"))?;
        verify_delegate_class(delegate_class)
            .map_err(|error| format!("registered delegate metadata mismatch: {error:?}"))?;
        let incompatible_class = objc_getClass(c_string("NSObject").as_ptr());
        if verify_delegate_class(incompatible_class).is_ok() {
            return Err("incompatible pre-existing class passed delegate verification".to_string());
        }
        let background_request = request.clone();
        let background = std::thread::spawn(move || {
            MacosCoreBluetoothBleLink::open(
                background_request,
                MacosCoreBluetoothTimeouts::default(),
            )
            .map(|_| ())
        })
        .join()
        .map_err(|_| "background-thread open probe panicked".to_string())?;
        match background {
            Err(BluetoothOpenError::Backend { message })
                if message.contains("requires the process main thread") => {}
            _ => return Err("background-thread open was not rejected before setup".to_string()),
        }
        let mut state =
            CoreBluetoothState::new(request.clone(), MacosCoreBluetoothTimeouts::default())
                .map_err(|error| format!("state setup failed: {error:?}"))?;
        state.notifications = NotificationQueue::new(NotificationQueueLimits {
            item_bytes: 2,
            queued_bytes: 2,
            items: 2,
        });
        let state = Rc::new(CallbackState::new(state));
        let registration = CallbackRegistration::new(&state);

        let object_class = objc_getClass(c_string("NSObject").as_ptr()) as Id;
        let peripheral = msg!(object_class, "new");
        let wrong_peripheral = msg!(object_class, "new");
        let string_class = objc_getClass(c_string("NSString").as_ptr()) as Id;
        let domain_name = CString::new("BVMS53SyntheticError").unwrap();
        let domain = msg!(string_class, "stringWithUTF8String:", domain_name.as_ptr());
        let error_class = objc_getClass(c_string("NSError").as_ptr()) as Id;
        let foreign_error = msg!(
            error_class,
            "errorWithDomain:code:userInfo:",
            domain,
            1isize,
            NIL
        );
        let notify_uuid = core_bluetooth_uuid(&request.notify_characteristic_uuid)
            .map_err(|error| format!("UUID setup failed: {error:?}"))?;
        let data = ns_data_with_bytes(&[0x31, 0x32])
            .map_err(|error| format!("NSData setup failed: {error:?}"))?;
        let characteristic_class =
            objc_getClass(c_string("CBMutableCharacteristic").as_ptr()) as Id;
        let characteristic = msg!(
            msg!(characteristic_class, "alloc"),
            "initWithType:properties:value:permissions:",
            notify_uuid,
            0x02usize,
            data,
            0x01usize
        );
        let wrong_characteristic = msg!(
            msg!(characteristic_class, "alloc"),
            "initWithType:properties:value:permissions:",
            notify_uuid,
            0x02usize,
            data,
            0x01usize
        );
        if [
            peripheral,
            wrong_peripheral,
            foreign_error,
            characteristic,
            wrong_characteristic,
        ]
        .contains(&NIL)
        {
            return Err("failed to create synthetic Objective-C fixture".to_string());
        }
        let retained_peripheral = retain(peripheral);
        let retained_characteristic = retain(characteristic);
        let _ = state.with_mut(|value| {
            value.peripheral = retained_peripheral;
            value.notify_characteristic = retained_characteristic;
        });
        let delegate = create_delegate(registration.as_ptr())
            .map_err(|error| format!("delegate setup failed: {error:?}"))?;
        let mut link = MacosCoreBluetoothBleLink {
            delegate,
            state: Rc::clone(&state),
            registration: Some(registration),
        };

        // Calls through Objective-C dispatch into the actually registered IMPs.
        let dispatch: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        let selector = sel("peripheral:didUpdateValueForCharacteristic:error:");
        dispatch(
            delegate,
            selector,
            peripheral,
            wrong_characteristic,
            foreign_error,
        );
        dispatch(
            delegate,
            selector,
            wrong_peripheral,
            characteristic,
            foreign_error,
        );
        if state
            .with(|value| value.notifications.has_items())
            .unwrap_or(true)
            || state
                .with(|value| value.error_message.is_some())
                .unwrap_or(true)
        {
            return Err("unselected callback changed link state".to_string());
        }
        dispatch(delegate, selector, peripheral, characteristic, NIL);
        if !state
            .with(|value| value.notifications.has_items())
            .unwrap_or(false)
        {
            return Err("selected callback did not enqueue notification".to_string());
        }
        dispatch(delegate, selector, peripheral, characteristic, NIL);
        if state.with(|value| value.notifications.terminal_error())
            != Some(Some(BluetoothTransportError::FrameTooLarge))
        {
            return Err("queue overflow did not latch typed error".to_string());
        }
        if link.read_notification("wrong-characteristic", &mut [])
            != Err(BluetoothTransportError::FrameTooLarge)
            || link.write_characteristic("wrong-characteristic", &[])
                != Err(BluetoothTransportError::FrameTooLarge)
        {
            return Err("terminal queue error did not take precedence".to_string());
        }

        drop(link);

        objc_release(peripheral);
        objc_release(wrong_peripheral);
        objc_release(characteristic);
        objc_release(wrong_characteristic);
        objc_release(notify_uuid);
        objc_release(data);
        run_nested_drop_selector_test()
    }
}

#[cfg(feature = "macos-no-radio-tests")]
pub fn run_incompatible_delegate_collision_test() -> Result<(), String> {
    unsafe {
        let _pool = AutoreleasePool::new()?;
        let superclass = objc_getClass(c_string("NSObject").as_ptr());
        let name = c_string("BoardVmCoreBluetoothBleDelegate_BVMS53_v1");
        if superclass.is_null() || !objc_getClass(name.as_ptr()).is_null() {
            return Err("delegate collision test did not start in a clean process".to_string());
        }
        let collision = objc_allocateClassPair(superclass, name.as_ptr(), 0);
        if collision.is_null() {
            return Err("could not allocate synthetic conflicting delegate class".to_string());
        }
        objc_registerClassPair(collision);
        match ensure_delegate_class() {
            Err(_) => Ok(()),
            Ok(_) => Err("incompatible pre-existing delegate class was accepted".to_string()),
        }
    }
}

#[cfg(feature = "macos-no-radio-tests")]
thread_local! {
    static NESTED_DROP_LINK: RefCell<Option<MacosCoreBluetoothBleLink>> = const { RefCell::new(None) };
    static NESTED_DROP_STATE: RefCell<Option<Weak<SharedCoreBluetoothState>>> = const { RefCell::new(None) };
    static NESTED_DROP_OWNER_SURVIVED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(feature = "macos-no-radio-tests")]
static NESTED_DROP_BYTES: [u8; 2] = [0x41, 0x42];

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn nested_drop_data_bytes(_this: Id, _cmd: Sel) -> *const c_void {
    let link = NESTED_DROP_LINK.with(|slot| slot.borrow_mut().take());
    drop(link);
    let alive =
        NESTED_DROP_STATE.with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade).is_some());
    NESTED_DROP_OWNER_SURVIVED.with(|flag| flag.set(alive));
    NESTED_DROP_BYTES.as_ptr().cast()
}

#[cfg(feature = "macos-no-radio-tests")]
fn run_nested_drop_selector_test() -> Result<(), String> {
    unsafe {
        let _pool = AutoreleasePool::new()?;
        let request = MacosCoreBluetoothBleOpenRequest {
            device: "nested-drop-test-device".to_string(),
            service_uuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            write_characteristic_uuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            notify_characteristic_uuid: "6e400003-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
        };
        let mut value =
            CoreBluetoothState::new(request.clone(), MacosCoreBluetoothTimeouts::default())
                .map_err(|error| format!("nested state setup failed: {error:?}"))?;
        value.notifications = NotificationQueue::new(NotificationQueueLimits {
            item_bytes: 2,
            queued_bytes: 2,
            items: 2,
        });
        let owner = Rc::new(CallbackState::new(value));
        let weak = Rc::downgrade(&owner);
        let registration = CallbackRegistration::new(&owner);

        let object_class = objc_getClass(c_string("NSObject").as_ptr()) as Id;
        let peripheral = msg!(object_class, "new");
        let notify_uuid = core_bluetooth_uuid(&request.notify_characteristic_uuid)
            .map_err(|error| format!("nested UUID setup failed: {error:?}"))?;
        let data = ns_data_with_bytes(&NESTED_DROP_BYTES)
            .map_err(|error| format!("nested NSData setup failed: {error:?}"))?;

        let dynamic_class = object_getClass(data);
        if dynamic_class.is_null() {
            return Err("NSData fixture has no dynamic class".to_string());
        }
        let reentrant_name = c_string("BVMS53ReentrantData_v1");
        let reentrant_class = objc_getClass(reentrant_name.as_ptr());
        let reentrant_class = if reentrant_class.is_null() {
            let class = objc_allocateClassPair(dynamic_class, reentrant_name.as_ptr(), 0);
            if class.is_null()
                || !class_addMethod(
                    class,
                    sel("bytes"),
                    nested_drop_data_bytes as *const c_void,
                    c_string("^v@:").as_ptr(),
                )
            {
                if !class.is_null() {
                    objc_disposeClassPair(class);
                }
                return Err("could not register reentrant NSData subclass".to_string());
            }
            objc_registerClassPair(class);
            class
        } else {
            let method = class_getInstanceMethod(reentrant_class, sel("bytes"));
            if method.is_null()
                || method_getImplementation(method) != nested_drop_data_bytes as *const c_void
                || CStr::from_ptr(method_getTypeEncoding(method)).to_bytes() != b"^v@:"
            {
                return Err("incompatible reentrant NSData test class".to_string());
            }
            reentrant_class
        };
        if object_setClass(data, reentrant_class) != dynamic_class {
            return Err("could not install reentrant NSData test class".to_string());
        }

        let characteristic_class =
            objc_getClass(c_string("CBMutableCharacteristic").as_ptr()) as Id;
        let characteristic = msg!(
            msg!(characteristic_class, "alloc"),
            "initWithType:properties:value:permissions:",
            notify_uuid,
            0x02usize,
            data,
            0x01usize
        );
        if peripheral == NIL || characteristic == NIL {
            return Err("could not create nested-drop fixture".to_string());
        }
        let retained_peripheral = retain(peripheral);
        let retained_characteristic = retain(characteristic);
        let _ = owner.with_mut(|state| {
            state.peripheral = retained_peripheral;
            state.notify_characteristic = retained_characteristic;
        });
        let delegate = create_delegate(registration.as_ptr())
            .map_err(|error| format!("nested delegate setup failed: {error:?}"))?;
        let link = MacosCoreBluetoothBleLink {
            delegate,
            state: Rc::clone(&owner),
            registration: Some(registration),
        };
        NESTED_DROP_STATE.with(|slot| *slot.borrow_mut() = Some(weak.clone()));
        NESTED_DROP_LINK.with(|slot| *slot.borrow_mut() = Some(link));
        drop(owner);

        let dispatch: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        dispatch(
            delegate,
            sel("peripheral:didUpdateValueForCharacteristic:error:"),
            peripheral,
            characteristic,
            NIL,
        );
        if NESTED_DROP_LINK.with(|slot| slot.borrow().is_some()) {
            return Err("nested bytes callback did not drop the link".to_string());
        }
        if !NESTED_DROP_OWNER_SURVIVED.with(std::cell::Cell::get) {
            return Err("callback-local Rc did not survive nested link teardown".to_string());
        }
        if weak.upgrade().is_some() {
            return Err("callback-local Rc was not released after selector return".to_string());
        }
        NESTED_DROP_STATE.with(|slot| *slot.borrow_mut() = None);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(notify_uuid);
        objc_release(data);
        Ok(())
    }
}

#[cfg(feature = "macos-no-radio-tests")]
struct AutoreleasePool(Id);

#[cfg(feature = "macos-no-radio-tests")]
impl AutoreleasePool {
    unsafe fn new() -> Result<Self, String> {
        let class = objc_getClass(c_string("NSAutoreleasePool").as_ptr());
        if class.is_null() {
            return Err("NSAutoreleasePool is unavailable".to_string());
        }
        let pool = msg!(class as Id, "new");
        if pool == NIL {
            Err("could not create autorelease pool".to_string())
        } else {
            Ok(Self(pool))
        }
    }
}

#[cfg(feature = "macos-no-radio-tests")]
impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        unsafe { send_void0(self.0, "drain") };
    }
}

fn c_string(value: &str) -> CString {
    CString::new(value).expect("Objective-C runtime strings must not contain NUL bytes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_timeouts_keep_event_loop_polling_responsive() {
        let timeouts = MacosCoreBluetoothTimeouts::default();

        assert!(timeouts.power_on_ms >= timeouts.poll_ms);
        assert!(timeouts.connect_ms >= timeouts.poll_ms);
        assert!(timeouts.io_ms >= timeouts.poll_ms);
        assert!(timeouts.poll_ms > 0);
    }
}
