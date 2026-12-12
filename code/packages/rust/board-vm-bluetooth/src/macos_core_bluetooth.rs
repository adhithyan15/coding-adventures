use crate::callback_state::{
    callback_owner, callback_registration_matches, CallbackRegistration, CallbackState,
};
use crate::notification_queue::{NotificationQueue, NotificationQueueLimits};
use crate::write_flight::{
    classify_io_wait_with_error, IoWaitDecision, WriteFlightId, WriteFlightLedger, WriteOutcome,
};
use crate::{
    BleGattIo, BluetoothOpenError, BluetoothTransportError, MacosCoreBluetoothBleConnector,
    MacosCoreBluetoothBleOpenRequest,
};
use objc_bridge::{
    msg, msg_ptr, msg_usize, objc_allocateClassPair, objc_getClass, objc_msgSend,
    objc_registerClassPair, object_getInstanceVariable, object_setInstanceVariable, retain, sel,
    CFRelease, CFStringGetCString, ClassPtr, Id, Sel, K_CF_STRING_ENCODING_UTF8, NIL,
};
use std::ffi::{c_void, CStr, CString};
use std::ops::Deref;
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
    // Objective-C BOOL is target-dependent. Keep these declarations local so
    // a Rust `bool` is never used for the x86_64 signed-byte return ABI.
    fn class_addIvar(
        cls: ClassPtr,
        name: *const std::ffi::c_char,
        size: usize,
        alignment: u8,
        types: *const std::ffi::c_char,
    ) -> ObjcBool;
    fn class_addMethod(
        cls: ClassPtr,
        name: Sel,
        imp: *const c_void,
        types: *const std::ffi::c_char,
    ) -> ObjcBool;
    fn class_getInstanceVariable(class: ClassPtr, name: *const std::ffi::c_char) -> *mut c_void;
    fn ivar_getOffset(ivar: *mut c_void) -> isize;
    fn ivar_getTypeEncoding(ivar: *mut c_void) -> *const std::ffi::c_char;
    fn class_getInstanceSize(class: ClassPtr) -> usize;
    fn class_getInstanceMethod(class: ClassPtr, selector: Sel) -> *mut c_void;
    fn method_getImplementation(method: *mut c_void) -> *const c_void;
    fn method_getTypeEncoding(method: *mut c_void) -> *const std::ffi::c_char;
    fn objc_disposeClassPair(class: ClassPtr);
    #[cfg(feature = "macos-no-radio-tests")]
    fn objc_initWeak(location: *mut Id, value: Id) -> Id;
    #[cfg(feature = "macos-no-radio-tests")]
    fn objc_loadWeakRetained(location: *mut Id) -> Id;
    #[cfg(feature = "macos-no-radio-tests")]
    fn objc_destroyWeak(location: *mut Id);
    #[cfg(feature = "macos-no-radio-tests")]
    fn objc_msgSendSuper(receiver: *const TestObjcSuper, selector: Sel) -> Id;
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

struct SharedCoreBluetoothState {
    core: CallbackState<CoreBluetoothState>,
    write_flight: WriteFlightLedger,
}

impl SharedCoreBluetoothState {
    fn new(state: CoreBluetoothState) -> Self {
        Self {
            core: CallbackState::new(state),
            write_flight: WriteFlightLedger::new(),
        }
    }
}

impl Deref for SharedCoreBluetoothState {
    type Target = CallbackState<CoreBluetoothState>;

    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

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

        let state = Rc::new(SharedCoreBluetoothState::new(unsafe {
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
        if let Err(manager) = try_install_manager(&state, manager) {
            unsafe { clear_delegate_state(delegate) };
            cleanup_unregistered_state(&state);
            unsafe {
                objc_release(manager);
                objc_release(delegate);
            }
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
                let terminal = state.notifications.terminal_error();
                let is_ready = ready(state);
                match classify_io_wait_with_error(
                    false,
                    terminal,
                    &mut state.error_message,
                    None,
                    is_ready,
                ) {
                    IoWaitDecision::Terminal(error) => IoWaitStatus::Terminal(error),
                    IoWaitDecision::CallbackError => IoWaitStatus::Link,
                    IoWaitDecision::Ready => IoWaitStatus::Ready,
                    IoWaitDecision::Pending => IoWaitStatus::Pending,
                    IoWaitDecision::BorrowConflict
                    | IoWaitDecision::WriteSucceeded
                    | IoWaitDecision::WriteFailed => unreachable!("read wait classification"),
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

    fn wait_until_write(&mut self, flight: WriteFlightId) -> Result<(), BluetoothTransportError> {
        let Some(timeout_ms) = self.state.with(|state| state.timeouts.io_ms) else {
            self.state.write_flight.abandon_or_discard(flight);
            return Err(BluetoothTransportError::Link);
        };
        let deadline = Deadline::new(timeout_ms);
        loop {
            if self.state.take_borrow_conflict() {
                self.state.write_flight.abandon_or_discard(flight);
                return Err(BluetoothTransportError::Link);
            }
            let status = self.state.with_mut(|state| {
                let terminal = state.notifications.terminal_error();
                let has_callback_error = state.error_message.is_some();
                let write_result = if terminal.is_none() && !has_callback_error {
                    self.state.write_flight.take_completed(flight)
                } else {
                    None
                };
                classify_io_wait_with_error(
                    false,
                    terminal,
                    &mut state.error_message,
                    write_result,
                    false,
                )
            });
            let status = match status {
                Some(status) => status,
                None => {
                    self.state.write_flight.abandon_or_discard(flight);
                    return Err(BluetoothTransportError::Link);
                }
            };
            match status {
                IoWaitDecision::BorrowConflict => {
                    self.state.write_flight.abandon_or_discard(flight);
                    return Err(BluetoothTransportError::Link);
                }
                IoWaitDecision::Terminal(error) => {
                    self.state.write_flight.abandon_or_discard(flight);
                    return Err(error);
                }
                IoWaitDecision::CallbackError | IoWaitDecision::WriteFailed => {
                    self.state.write_flight.abandon_or_discard(flight);
                    return Err(BluetoothTransportError::Link);
                }
                IoWaitDecision::WriteSucceeded => return Ok(()),
                IoWaitDecision::Ready => unreachable!("write wait is not readiness-based"),
                IoWaitDecision::Pending => {}
            }
            if deadline.expired() {
                self.state.write_flight.abandon_or_discard(flight);
                return Err(BluetoothTransportError::Link);
            }
            if unsafe { pump_run_loop_once(self.poll_ms()) }.is_err() {
                self.state.write_flight.abandon_or_discard(flight);
                return Err(BluetoothTransportError::Link);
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

    fn recheck_write_admission(
        &self,
        characteristic_uuid: &str,
        peripheral: Id,
        characteristic: Id,
    ) -> Result<(), BluetoothTransportError> {
        if self.state.take_borrow_conflict() || !self.current_registration_matches() {
            return Err(BluetoothTransportError::Link);
        }
        self.state
            .with_mut(|state| {
                if let Some(error) = state.notifications.terminal_error() {
                    return Err(error);
                }
                if state.error_message.take().is_some()
                    || state.peripheral != peripheral
                    || state.write_characteristic != characteristic
                    || !characteristic_uuid
                        .eq_ignore_ascii_case(&state.request.write_characteristic_uuid)
                    || !self.state.write_flight.is_idle()
                {
                    return Err(BluetoothTransportError::Link);
                }
                Ok(())
            })
            .ok_or(BluetoothTransportError::Link)?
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
        if self.state.take_borrow_conflict() || !self.current_registration_matches() {
            return Err(BluetoothTransportError::Link);
        }
        let admission = self
            .state
            .with_mut(|state| {
                if let Some(error) = state.notifications.terminal_error() {
                    return Err(error);
                }
                if state.error_message.take().is_some()
                    || !characteristic_uuid
                        .eq_ignore_ascii_case(&state.request.write_characteristic_uuid)
                    || state.peripheral == NIL
                    || state.write_characteristic == NIL
                    || !self.state.write_flight.is_idle()
                {
                    return Err(BluetoothTransportError::Link);
                }
                Ok((state.peripheral, state.write_characteristic))
            })
            .ok_or(BluetoothTransportError::Link)??;

        let peripheral = unsafe { retain(admission.0) };
        // `retain` is an Objective-C call. It can reenter teardown, so do not
        // dereference the saved characteristic until registration and both
        // selected identities, terminal error, and write-flight state have
        // been checked again.
        if let Err(error) =
            self.recheck_write_admission(characteristic_uuid, admission.0, admission.1)
        {
            if peripheral != NIL {
                unsafe { objc_release(peripheral) };
            }
            return Err(error);
        }
        if peripheral == NIL {
            return Err(BluetoothTransportError::Link);
        }
        let characteristic = unsafe { retain(admission.1) };
        if let Err(error) =
            self.recheck_write_admission(characteristic_uuid, admission.0, admission.1)
        {
            unsafe {
                if characteristic != NIL {
                    objc_release(characteristic);
                }
                objc_release(peripheral);
            }
            return Err(error);
        }
        if characteristic == NIL {
            unsafe { objc_release(peripheral) };
            return Err(BluetoothTransportError::Link);
        }
        let data_result = unsafe { ns_data_with_bytes(bytes) };
        let admission_result =
            self.recheck_write_admission(characteristic_uuid, admission.0, admission.1);
        let data = match (data_result, admission_result) {
            (Ok(data), Ok(())) => data,
            (Ok(data), Err(error)) => {
                unsafe {
                    objc_release(data);
                    objc_release(characteristic);
                    objc_release(peripheral);
                }
                return Err(error);
            }
            (Err(error), Ok(())) => {
                unsafe {
                    objc_release(characteristic);
                    objc_release(peripheral);
                }
                return Err(error);
            }
            (Err(_), Err(error)) => {
                unsafe {
                    objc_release(characteristic);
                    objc_release(peripheral);
                }
                return Err(error);
            }
        };

        let flight = self.state.with_mut(|state| {
            if let Some(error) = state.notifications.terminal_error() {
                return Err(error);
            }
            if state.error_message.take().is_some()
                || state.peripheral != admission.0
                || state.write_characteristic != admission.1
                || !characteristic_uuid
                    .eq_ignore_ascii_case(&state.request.write_characteristic_uuid)
            {
                return Err(BluetoothTransportError::Link);
            }
            self.state
                .write_flight
                .begin()
                .map_err(|_error| BluetoothTransportError::Link)
        });
        let flight = match flight {
            Some(Ok(flight)) if unsafe { registration_matches(self.delegate, &self.state) } => {
                flight
            }
            Some(Ok(flight)) => {
                self.state.write_flight.cancel_unsent(flight);
                unsafe {
                    objc_release(data);
                    objc_release(characteristic);
                    objc_release(peripheral);
                }
                return Err(BluetoothTransportError::Link);
            }
            Some(Err(error)) => {
                unsafe {
                    objc_release(data);
                    objc_release(characteristic);
                    objc_release(peripheral);
                }
                return Err(error);
            }
            None => {
                unsafe {
                    objc_release(data);
                    objc_release(characteristic);
                    objc_release(peripheral);
                }
                return Err(BluetoothTransportError::Link);
            }
        };
        unsafe {
            send_void_write_value(peripheral, data, characteristic);
            objc_release(data);
            objc_release(characteristic);
            objc_release(peripheral);
        }
        if !self.current_registration_matches() {
            return Err(BluetoothTransportError::Link);
        }
        self.wait_until_write(flight)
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
        self.state.write_flight.invalidate();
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

fn try_install_manager(state: &SharedCoreBluetoothState, manager: Id) -> Result<(), Id> {
    if state.with_mut(|value| value.manager = manager).is_some() {
        Ok(())
    } else {
        Err(manager)
    }
}

fn install_service_if_array_ready(
    state: &SharedCoreBluetoothState,
    retained_service: Id,
    array: Id,
) -> Option<Id> {
    if array == NIL {
        unsafe { objc_release(retained_service) };
        return None;
    }
    match state.with_mut(|value| std::mem::replace(&mut value.service, retained_service)) {
        Some(old) => Some(old),
        None => {
            unsafe { objc_release(retained_service) };
            None
        }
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
    if !objc_bool_to_rust(class_addIvar(
        cls,
        ivar_name.as_ptr(),
        std::mem::size_of::<*const SharedCoreBluetoothState>(),
        std::mem::align_of::<*const SharedCoreBluetoothState>().trailing_zeros() as u8,
        c_string("^v").as_ptr(),
    )) {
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
    if objc_bool_to_rust(class_addMethod(
        cls,
        sel(selector),
        implementation,
        c_string(types).as_ptr(),
    )) {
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

    unsafe fn selected(&self, predicate: impl FnOnce(&CoreBluetoothState) -> bool) -> bool {
        self.still_registered() && self.state.with(predicate).unwrap_or(false)
    }
}

impl Drop for CallbackLease {
    fn drop(&mut self) {
        unsafe { objc_release(self.receiver) };
    }
}

fn selected_notification_matches(
    state: &CoreBluetoothState,
    peripheral: Id,
    characteristic: Id,
) -> bool {
    state.peripheral != NIL
        && state.notify_characteristic != NIL
        && state.peripheral == peripheral
        && state.notify_characteristic == characteristic
}

fn selected_service_matches(state: &CoreBluetoothState, peripheral: Id) -> bool {
    state.peripheral != NIL && state.peripheral == peripheral
}

fn selected_manager_matches(state: &CoreBluetoothState, manager: Id) -> bool {
    state.manager != NIL && state.manager == manager
}

fn selected_characteristic_service_matches(
    state: &CoreBluetoothState,
    peripheral: Id,
    service: Id,
) -> bool {
    selected_service_matches(state, peripheral) && state.service == service
}

fn selected_write_matches(state: &CoreBluetoothState, peripheral: Id, characteristic: Id) -> bool {
    selected_service_matches(state, peripheral)
        && state.write_characteristic != NIL
        && state.write_characteristic == characteristic
}

fn set_callback_error_if(
    state: &SharedCoreBluetoothState,
    selected: impl FnOnce(&CoreBluetoothState) -> bool,
    message: String,
) -> bool {
    state
        .with_mut(|value| {
            if selected(value) {
                value.set_error(message);
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
}

extern "C" fn central_manager_did_update_state(this: Id, _cmd: Sel, central: Id) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if !lease.selected(|state| selected_manager_matches(state, central)) {
            return;
        }
        let manager_state = send_manager_state(central);
        if !lease.selected(|state| selected_manager_matches(state, central)) {
            return;
        }
        if manager_state == CB_MANAGER_STATE_POWERED_ON {
            let _ = lease.state.with_mut(|state| {
                if selected_manager_matches(state, central) {
                    state.powered_on = true;
                }
            });
        } else if matches!(manager_state, 2..=4) {
            let device = lease.state.with(|state| state.request.device.clone());
            if let Some(device) = device {
                if lease.still_registered() {
                    let _ = set_callback_error_if(
                        &lease.state,
                        |state| selected_manager_matches(state, central),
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
            .selected(|state| selected_manager_matches(state, central) && state.peripheral == NIL)
        {
            return;
        }
        let retained_peripheral = retain(peripheral);
        if retained_peripheral == NIL
            || !lease.selected(|state| {
                selected_manager_matches(state, central) && state.peripheral == NIL
            })
        {
            objc_release(retained_peripheral);
            return;
        }
        // This local +1 is independent of the reference transferred into the
        // state, so reentrant stopScan teardown cannot invalidate the value
        // used by the remainder of this callback.
        let callback_peripheral = retain(retained_peripheral);
        if callback_peripheral == NIL || !lease.still_registered() {
            objc_release(callback_peripheral);
            objc_release(retained_peripheral);
            return;
        }
        if !lease
            .state
            .with_mut(|state| {
                if selected_manager_matches(state, central) && state.peripheral == NIL {
                    state.peripheral = retained_peripheral;
                    state.scanning = false;
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false)
        {
            objc_release(callback_peripheral);
            objc_release(retained_peripheral);
            return;
        }
        send_void0(central, "stopScan");
        if !lease.selected(|state| {
            selected_manager_matches(state, central)
                && selected_service_matches(state, retained_peripheral)
        }) {
            objc_release(callback_peripheral);
            return;
        }
        send_void_id(callback_peripheral, "setDelegate:", this);
        if !lease.selected(|state| {
            selected_manager_matches(state, central)
                && selected_service_matches(state, retained_peripheral)
        }) {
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
    central: Id,
    peripheral: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if !lease.selected(|state| {
            selected_manager_matches(state, central) && selected_service_matches(state, peripheral)
        }) {
            return;
        }
        let array = lease
            .state
            .with(|state| state.service_uuid_array)
            .unwrap_or(NIL);
        let array = retain(array);
        if array == NIL {
            return;
        }
        if lease.selected(|state| {
            selected_manager_matches(state, central) && selected_service_matches(state, peripheral)
        }) {
            send_void_id(peripheral, "discoverServices:", array);
        }
        objc_release(array);
    }
}

extern "C" fn central_manager_did_fail_to_connect_peripheral(
    this: Id,
    _cmd: Sel,
    central: Id,
    peripheral: Id,
    error: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if !lease.selected(|state| {
            selected_manager_matches(state, central) && selected_service_matches(state, peripheral)
        }) {
            return;
        }
        let device = lease.state.with(|state| state.request.device.clone());
        let description = error_description(error);
        if lease.still_registered() {
            if let Some(device) = device {
                let _ = set_callback_error_if(
                    &lease.state,
                    |state| {
                        selected_manager_matches(state, central)
                            && selected_service_matches(state, peripheral)
                    },
                    format!("CoreBluetooth failed to connect to {device}: {description}"),
                );
            }
        }
    }
}

extern "C" fn central_manager_did_disconnect_peripheral(
    this: Id,
    _cmd: Sel,
    central: Id,
    peripheral: Id,
    error: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if error != NIL {
            if !lease.selected(|state| {
                selected_manager_matches(state, central)
                    && selected_service_matches(state, peripheral)
            }) {
                return;
            }
            let device = lease.state.with(|state| state.request.device.clone());
            let description = error_description(error);
            if lease.still_registered() {
                if let Some(device) = device {
                    let _ = set_callback_error_if(
                        &lease.state,
                        |state| {
                            selected_manager_matches(state, central)
                                && selected_service_matches(state, peripheral)
                        },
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
            if !lease
                .state
                .with(|state| selected_service_matches(state, peripheral))
                .unwrap_or(false)
            {
                return;
            }
            let device = lease.state.with(|state| state.request.device.clone());
            let description = error_description(error);
            if lease.still_registered() {
                if let Some(device) = device {
                    let _ = set_callback_error_if(
                        &lease.state,
                        |state| selected_service_matches(state, peripheral),
                        format!("CoreBluetooth failed to discover BLE services on {device}: {description}"),
                    );
                }
            }
            return;
        }
        if !lease
            .state
            .with(|state| selected_service_matches(state, peripheral))
            .unwrap_or(false)
        {
            return;
        }
        let services_raw = msg!(peripheral, "services");
        if !lease.selected(|state| selected_service_matches(state, peripheral)) {
            return;
        }
        let services = retain(services_raw);
        if !lease.selected(|state| selected_service_matches(state, peripheral)) {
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
                let _ = set_callback_error_if(
                    &lease.state,
                    |state| selected_service_matches(state, peripheral),
                    format!("CoreBluetooth did not find service {service_uuid} on {device}"),
                );
            }
            return;
        };
        if !lease.selected(|state| selected_service_matches(state, peripheral)) {
            objc_release(services);
            return;
        }
        let retained_service = retain(service);
        objc_release(services);
        if !lease.selected(|state| selected_service_matches(state, peripheral)) {
            objc_release(retained_service);
            return;
        }
        let array = lease
            .state
            .with(|state| state.characteristic_uuid_array)
            .unwrap_or(NIL);
        let array = retain(array);
        if !lease.selected(|state| selected_service_matches(state, peripheral)) {
            objc_release(retained_service);
            objc_release(array);
            return;
        }
        // Keep a separate local +1 for the foreign send. The original +1 is
        // transferred to `state.service` only after every fallible check.
        let callback_service = retain(retained_service);
        if callback_service == NIL
            || !lease.selected(|state| selected_service_matches(state, peripheral))
        {
            objc_release(retained_service);
            objc_release(callback_service);
            objc_release(array);
            return;
        }
        let Some(old) = install_service_if_array_ready(&lease.state, retained_service, array)
        else {
            objc_release(callback_service);
            objc_release(array);
            return;
        };
        if !lease.selected(|state| {
            selected_service_matches(state, peripheral) && state.service == retained_service
        }) {
            objc_release(old);
            objc_release(callback_service);
            objc_release(array);
            return;
        }
        objc_release(old);
        if lease.selected(|state| {
            selected_service_matches(state, peripheral) && state.service == retained_service
        }) {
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
            if !lease
                .state
                .with(|state| selected_characteristic_service_matches(state, peripheral, service))
                .unwrap_or(false)
            {
                return;
            }
            let device = lease.state.with(|state| state.request.device.clone());
            let description = error_description(error);
            if lease.still_registered() {
                if let Some(device) = device {
                    let _ = set_callback_error_if(
                        &lease.state,
                        |state| selected_characteristic_service_matches(state, peripheral, service),
                        format!("CoreBluetooth failed to discover BLE characteristics on {device}: {description}"),
                    );
                }
            }
            return;
        }
        if !lease
            .state
            .with(|state| selected_characteristic_service_matches(state, peripheral, service))
            .unwrap_or(false)
        {
            return;
        }

        let characteristics_raw = msg!(service, "characteristics");
        if !lease
            .selected(|state| selected_characteristic_service_matches(state, peripheral, service))
        {
            return;
        }
        let characteristics = retain(characteristics_raw);
        if characteristics == NIL
            || !lease.selected(|state| {
                selected_characteristic_service_matches(state, peripheral, service)
            })
        {
            objc_release(characteristics);
            return;
        }
        let count = msg_usize!(characteristics, "count");
        if !lease
            .selected(|state| selected_characteristic_service_matches(state, peripheral, service))
        {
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
            if !lease.selected(|state| {
                selected_characteristic_service_matches(state, peripheral, service)
            }) {
                break;
            }
            let uuid = msg!(characteristic, "UUID");
            if !lease.selected(|state| {
                selected_characteristic_service_matches(state, peripheral, service)
            }) {
                break;
            }
            if found_write == NIL && uuid_matches(uuid, &write_uuid) {
                if !lease.selected(|state| {
                    selected_characteristic_service_matches(state, peripheral, service)
                }) {
                    break;
                }
                found_write = retain(characteristic);
            }
            if !lease.selected(|state| {
                selected_characteristic_service_matches(state, peripheral, service)
            }) {
                break;
            }
            if found_notify == NIL && uuid_matches(uuid, &notify_uuid) {
                if !lease.selected(|state| {
                    selected_characteristic_service_matches(state, peripheral, service)
                }) {
                    break;
                }
                found_notify = retain(characteristic);
            }
            if !lease.selected(|state| {
                selected_characteristic_service_matches(state, peripheral, service)
            }) {
                break;
            }
        }
        objc_release(characteristics);
        if !lease
            .selected(|state| selected_characteristic_service_matches(state, peripheral, service))
        {
            objc_release(found_write);
            objc_release(found_notify);
            return;
        }
        if found_write == NIL {
            let _ = set_callback_error_if(
                &lease.state,
                |state| selected_characteristic_service_matches(state, peripheral, service),
                format!("CoreBluetooth did not find write characteristic {write_text} on {device}"),
            );
            objc_release(found_notify);
            return;
        }
        if found_notify == NIL {
            let _ = set_callback_error_if(
                &lease.state,
                |state| selected_characteristic_service_matches(state, peripheral, service),
                format!(
                    "CoreBluetooth did not find notify characteristic {notify_text} on {device}"
                ),
            );
            objc_release(found_write);
            return;
        }
        let selected_notify = retain(found_notify);
        if selected_notify == NIL
            || !lease.selected(|state| {
                selected_characteristic_service_matches(state, peripheral, service)
            })
        {
            objc_release(found_write);
            objc_release(found_notify);
            objc_release(selected_notify);
            return;
        }
        let old = lease.state.with_mut(|state| {
            if !selected_characteristic_service_matches(state, peripheral, service) {
                return None;
            }
            Some((
                std::mem::replace(&mut state.write_characteristic, found_write),
                std::mem::replace(&mut state.notify_characteristic, found_notify),
            ))
        });
        let Some(Some((old_write, old_notify))) = old else {
            objc_release(found_write);
            objc_release(found_notify);
            objc_release(selected_notify);
            return;
        };
        objc_release(old_write);
        objc_release(old_notify);
        if lease.selected(|state| {
            selected_characteristic_service_matches(state, peripheral, service)
                && state.notify_characteristic == found_notify
        }) {
            send_void_bool_id(
                peripheral,
                "setNotifyValue:forCharacteristic:",
                true,
                selected_notify,
            );
        }
        objc_release(selected_notify);
        if lease.selected(|state| {
            selected_characteristic_service_matches(state, peripheral, service)
                && state.notify_characteristic == found_notify
        }) {
            let _ = lease.state.with_mut(|state| {
                if selected_characteristic_service_matches(state, peripheral, service)
                    && state.notify_characteristic == found_notify
                {
                    state.ready = true;
                }
            });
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
            .with(|state| selected_notification_matches(state, peripheral, characteristic))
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
                    let _ = set_callback_error_if(
                        &lease.state,
                        |state| {
                            selected_notification_matches(state, peripheral, characteristic)
                                && state.notifications.terminal_error().is_none()
                        },
                        format!("CoreBluetooth failed to read BLE notification from {device}: {description}"),
                    );
                }
            }
            return;
        }
        let data = msg!(characteristic, "value");
        if data == NIL
            || !lease.selected(|state| {
                selected_notification_matches(state, peripheral, characteristic)
                    && state.notifications.terminal_error().is_none()
            })
        {
            return;
        }
        let data = retain(data);
        if data == NIL
            || !lease.selected(|state| {
                selected_notification_matches(state, peripheral, characteristic)
                    && state.notifications.terminal_error().is_none()
            })
        {
            objc_release(data);
            return;
        }
        let len = msg_usize!(data, "length");
        if !lease.selected(|state| {
            state.peripheral == peripheral
                && state.notify_characteristic == characteristic
                && state.notifications.terminal_error().is_none()
        }) {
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
        let copy_allowed = lease
            .state
            .with(|state| {
                selected_notification_matches(state, peripheral, characteristic)
                    && state.notifications.terminal_error().is_none()
                    && state.notifications.is_reserved(reservation)
            })
            .unwrap_or(false);
        if !copy_allowed {
            // The pointer remains registered, so the state is still owned.
            // Cancellation is generation-checked and is harmless if a nested
            // overflow already invalidated this reservation.
            let _ = lease
                .state
                .with_mut(|state| state.notifications.cancel(reservation));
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
    peripheral: Id,
    characteristic: Id,
    error: Id,
) {
    unsafe {
        let Some(lease) = CallbackLease::acquire(this) else {
            return;
        };
        if !lease.selected(|state| selected_write_matches(state, peripheral, characteristic)) {
            return;
        }
        let Some(flight) = lease.state.write_flight.callback_id() else {
            return;
        };
        if !lease.selected(|state| selected_write_matches(state, peripheral, characteristic)) {
            return;
        }
        let outcome = if error == NIL {
            WriteOutcome::Succeeded
        } else {
            WriteOutcome::Failed
        };
        lease.state.write_flight.complete(flight, outcome);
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
    #[cfg(feature = "macos-no-radio-tests")]
    WRITE_TEST_DATA_ALLOCATIONS.with(|count| count.set(count.get().saturating_add(1)));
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
        let state = Rc::new(SharedCoreBluetoothState::new(state));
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
        let worker_target = delegate as usize;
        let worker_selector = selector as usize;
        let worker_peripheral = peripheral as usize;
        let worker_characteristic = characteristic as usize;
        let worker_error = foreign_error as usize;
        std::thread::spawn(move || {
            let dispatch: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
                std::mem::transmute(objc_msgSend as *const ());
            dispatch(
                worker_target as Id,
                worker_selector as Sel,
                worker_peripheral as Id,
                worker_characteristic as Id,
                worker_error as Id,
            );
        })
        .join()
        .map_err(|_| "worker selector probe panicked".to_string())?;
        if state
            .with(|value| value.notifications.has_items() || value.error_message.is_some())
            .unwrap_or(true)
        {
            return Err("worker-thread selector accessed callback state".to_string());
        }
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

        // This separate case deliberately owns a test +1 so it can call a
        // selector after Drop has cleared the registered state pointer.
        let detached_delegate = retain(link.delegate);
        drop(link);
        if !registered_state(detached_delegate).is_null() {
            objc_release(detached_delegate);
            return Err("link Drop did not clear the delegate state pointer".to_string());
        }
        dispatch(
            detached_delegate,
            selector,
            peripheral,
            characteristic,
            foreign_error,
        );
        if state.with(|value| value.notifications.terminal_error())
            != Some(Some(BluetoothTransportError::FrameTooLarge))
        {
            objc_release(detached_delegate);
            return Err("cleared-pointer selector touched detached callback state".to_string());
        }
        objc_release(detached_delegate);

        objc_release(peripheral);
        objc_release(wrong_peripheral);
        objc_release(characteristic);
        objc_release(wrong_characteristic);
        objc_release(notify_uuid);
        objc_release(data);
        run_nested_drop_selector_test()?;
        run_selected_identity_reentry_test()?;
        run_missing_write_characteristic_test()?;
        run_partial_refusal_ownership_tests()?;
        run_wait_pump_selector_test()?;
        run_void_dispatch_wrapper_tests()?;
        run_write_completion_tests()
    }
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn synthetic_write_peripheral_class() -> Result<ClassPtr, String> {
    if let Some(class) = SYNTHETIC_WRITE_PERIPHERAL_CLASS.get() {
        return Ok(*class as ClassPtr);
    }
    let class = objc_allocateClassPair(
        objc_getClass(c_string("NSObject").as_ptr()),
        c_string("BoardVmSyntheticWritePeripheral_BVMS58_v1").as_ptr(),
        0,
    );
    if class.is_null() {
        return Err("could not allocate synthetic writer peripheral".to_string());
    }
    if let Err(error) = register_test_method(
        class,
        "writeValue:forCharacteristic:type:",
        synthetic_write_value as *const c_void,
        "v@:@@q",
    ) {
        objc_disposeClassPair(class);
        return Err(error);
    }
    if let Err(error) = register_test_method(
        class,
        "setDelegate:",
        synthetic_void_id as *const c_void,
        "v@:@",
    ) {
        objc_disposeClassPair(class);
        return Err(error);
    }
    if let Err(error) = register_test_method(
        class,
        "retain",
        synthetic_peripheral_retain as *const c_void,
        "@@:",
    ) {
        objc_disposeClassPair(class);
        return Err(error);
    }
    objc_registerClassPair(class);
    SYNTHETIC_WRITE_PERIPHERAL_CLASS
        .set(class as usize)
        .map_err(|_| "synthetic writer peripheral class raced registration".to_string())?;
    Ok(class)
}

#[cfg(feature = "macos-no-radio-tests")]
static SYNTHETIC_COUNTED_CHARACTERISTIC_CLASS: OnceLock<usize> = OnceLock::new();

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn synthetic_counted_characteristic_class() -> Result<ClassPtr, String> {
    if let Some(class) = SYNTHETIC_COUNTED_CHARACTERISTIC_CLASS.get() {
        return Ok(*class as ClassPtr);
    }
    let class = objc_allocateClassPair(
        objc_getClass(c_string("NSObject").as_ptr()),
        c_string("BoardVmCountedCharacteristic_BVMS58_v1").as_ptr(),
        0,
    );
    if class.is_null() {
        return Err("could not allocate counted synthetic characteristic".to_string());
    }
    if let Err(error) = register_test_method(
        class,
        "retain",
        synthetic_characteristic_retain as *const c_void,
        "@@:",
    ) {
        objc_disposeClassPair(class);
        return Err(error);
    }
    objc_registerClassPair(class);
    SYNTHETIC_COUNTED_CHARACTERISTIC_CLASS
        .set(class as usize)
        .map_err(|_| "counted characteristic class raced registration".to_string())?;
    Ok(class)
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn retain_super(this: Id) -> Id {
    let superclass = objc_getClass(c_string("NSObject").as_ptr());
    let receiver = TestObjcSuper {
        receiver: this,
        super_class: superclass,
    };
    objc_msgSendSuper(&receiver, sel("retain"))
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_peripheral_retain(this: Id, _cmd: Sel) -> Id {
    if WRITE_TEST_REPLACE_ON_RETAIN.with(std::cell::Cell::get) {
        WRITE_TEST_REPLACE_ON_RETAIN.with(|flag| flag.set(false));
        let overflow = WRITE_TEST_OVERFLOW_ON_RETAIN.with(std::cell::Cell::get);
        WRITE_TEST_OVERFLOW_ON_RETAIN.with(|flag| flag.set(false));
        let replacement = WRITE_TEST_REPLACEMENT_CHARACTERISTIC.with(std::cell::Cell::get);
        if replacement != NIL {
            unsafe {
                let owned_replacement = retain(replacement);
                let old = WRITE_TEST_STATE.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .and_then(Weak::upgrade)
                        .and_then(|state| {
                            state.with_mut(|value| {
                                let old = std::mem::replace(
                                    &mut value.write_characteristic,
                                    owned_replacement,
                                );
                                if overflow {
                                    let _ = value.notifications.reserve(
                                        crate::notification_queue::MAX_NOTIFICATION_BYTES + 1,
                                    );
                                }
                                old
                            })
                        })
                });
                if let Some(old) = old {
                    objc_release(old);
                } else {
                    objc_release(owned_replacement);
                }
            }
        }
    }
    unsafe { retain_super(this) }
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_characteristic_retain(this: Id, _cmd: Sel) -> Id {
    WRITE_TEST_CHARACTERISTIC_RETAINS.with(|counter| {
        counter.set(counter.get().saturating_add(1));
    });
    unsafe { retain_super(this) }
}

#[cfg(feature = "macos-no-radio-tests")]
static SYNTHETIC_WRITE_MANAGER_CLASS: OnceLock<usize> = OnceLock::new();

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn synthetic_write_manager_class() -> Result<ClassPtr, String> {
    if let Some(class) = SYNTHETIC_WRITE_MANAGER_CLASS.get() {
        return Ok(*class as ClassPtr);
    }
    let class = objc_allocateClassPair(
        objc_getClass(c_string("NSObject").as_ptr()),
        c_string("BoardVmSyntheticWriteManager_BVMS58_v1").as_ptr(),
        0,
    );
    if class.is_null() {
        return Err("could not allocate synthetic writer manager".to_string());
    }
    for (selector, implementation, encoding) in [
        ("stopScan", synthetic_void0 as *const c_void, "v@:"),
        (
            "cancelPeripheralConnection:",
            synthetic_void_id as *const c_void,
            "v@:@",
        ),
    ] {
        if let Err(error) = register_test_method(class, selector, implementation, encoding) {
            objc_disposeClassPair(class);
            return Err(error);
        }
    }
    objc_registerClassPair(class);
    SYNTHETIC_WRITE_MANAGER_CLASS
        .set(class as usize)
        .map_err(|_| "synthetic writer manager class raced registration".to_string())?;
    Ok(class)
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_void0(_this: Id, _cmd: Sel) {}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_void_id(_this: Id, _cmd: Sel, _value: Id) {}

#[cfg(feature = "macos-no-radio-tests")]
static SYNTHETIC_WRITE_ERROR_CLASS: OnceLock<usize> = OnceLock::new();

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn synthetic_write_error() -> Result<Id, String> {
    if let Some(class) = SYNTHETIC_WRITE_ERROR_CLASS.get() {
        let error = msg!(*class as Id, "new");
        return if error == NIL {
            Err("could not instantiate hostile write error".to_string())
        } else {
            Ok(error)
        };
    }
    let class = objc_allocateClassPair(
        objc_getClass(c_string("NSObject").as_ptr()),
        c_string("BoardVmHostileWriteError_BVMS58_v1").as_ptr(),
        0,
    );
    if class.is_null() {
        return Err("could not allocate hostile write error".to_string());
    }
    if let Err(error) = register_test_method(
        class,
        "localizedDescription",
        hostile_write_error_description as *const c_void,
        "@@:",
    ) {
        objc_disposeClassPair(class);
        return Err(error);
    }
    objc_registerClassPair(class);
    SYNTHETIC_WRITE_ERROR_CLASS
        .set(class as usize)
        .map_err(|_| "hostile error class raced registration".to_string())?;
    let error = msg!(class as Id, "new");
    if error == NIL {
        Err("could not instantiate hostile write error".to_string())
    } else {
        Ok(error)
    }
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn hostile_write_error_description(_this: Id, _cmd: Sel) -> Id {
    WRITE_TEST_DESCRIPTION_CALLS.with(|calls| calls.set(calls.get().saturating_add(1)));
    unsafe {
        let string_class = objc_getClass(c_string("NSString").as_ptr()) as Id;
        msg!(
            string_class,
            "stringWithUTF8String:",
            c"hostile write detail".as_ptr()
        )
    }
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_write_value(
    this: Id,
    _cmd: Sel,
    _data: Id,
    characteristic: Id,
    _write_type: isize,
) {
    WRITE_TEST_SENDS.with(|sends| sends.set(sends.get().saturating_add(1)));
    let mode = WRITE_TEST_MODE.with(std::cell::Cell::get);
    if mode == 0 {
        return;
    }
    let delegate = WRITE_TEST_DELEGATE.with(std::cell::Cell::get);
    let error = if mode == 2 {
        WRITE_TEST_ERROR.with(std::cell::Cell::get)
    } else {
        NIL
    };
    if delegate != NIL {
        let dispatch: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe {
            dispatch(
                delegate,
                sel("peripheral:didWriteValueForCharacteristic:error:"),
                this,
                characteristic,
                error,
            );
            if mode == 3 {
                dispatch(
                    delegate,
                    sel("peripheral:didWriteValueForCharacteristic:error:"),
                    this,
                    characteristic,
                    WRITE_TEST_ERROR.with(std::cell::Cell::get),
                );
            }
        }
    }
    if WRITE_TEST_OVERFLOW_AFTER_CALLBACK.with(std::cell::Cell::get) {
        WRITE_TEST_STATE.with(|slot| {
            if let Some(state) = slot.borrow().as_ref().and_then(Weak::upgrade) {
                let _ = state.with_mut(|value| {
                    value
                        .notifications
                        .reserve(crate::notification_queue::MAX_NOTIFICATION_BYTES + 1)
                });
            }
        });
    }
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn new_write_test_link() -> Result<
    (
        MacosCoreBluetoothBleLink,
        Id,
        Id,
        Id,
        Rc<SharedCoreBluetoothState>,
    ),
    String,
> {
    let request = MacosCoreBluetoothBleOpenRequest {
        device: "write-flight-test-device".to_string(),
        service_uuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
        write_characteristic_uuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
        notify_characteristic_uuid: "6e400003-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
    };
    let timeouts = MacosCoreBluetoothTimeouts {
        io_ms: 0,
        ..MacosCoreBluetoothTimeouts::default()
    };
    let state = Rc::new(SharedCoreBluetoothState::new(
        CoreBluetoothState::new(request, timeouts)
            .map_err(|error| format!("write fixture state failed: {error:?}"))?,
    ));
    let registration = CallbackRegistration::new(&state);
    let peripheral_class = match synthetic_write_peripheral_class() {
        Ok(class) => class,
        Err(error) => {
            cleanup_unregistered_state(&state);
            drop(registration);
            return Err(error);
        }
    };
    let manager_class = match synthetic_write_manager_class() {
        Ok(class) => class,
        Err(error) => {
            cleanup_unregistered_state(&state);
            drop(registration);
            return Err(error);
        }
    };
    let peripheral = msg!(peripheral_class as Id, "new");
    let characteristic = msg!(objc_getClass(c_string("NSObject").as_ptr()) as Id, "new");
    let manager = msg!(manager_class as Id, "new");
    if peripheral == NIL || characteristic == NIL || manager == NIL {
        for object in [peripheral, characteristic, manager] {
            objc_release(object);
        }
        cleanup_unregistered_state(&state);
        drop(registration);
        return Err("could not allocate synthetic write handles".to_string());
    }
    // Retain foreign objects before taking the callback-state borrow.
    let retained_manager = retain(manager);
    let retained_peripheral = retain(peripheral);
    let retained_characteristic = retain(characteristic);
    if [
        retained_manager,
        retained_peripheral,
        retained_characteristic,
    ]
    .contains(&NIL)
    {
        for object in [
            retained_manager,
            retained_peripheral,
            retained_characteristic,
        ] {
            objc_release(object);
        }
        for object in [peripheral, characteristic, manager] {
            objc_release(object);
        }
        cleanup_unregistered_state(&state);
        drop(registration);
        return Err("could not retain synthetic write handles".to_string());
    }
    let installed = state.with_mut(|value| {
        value.manager = retained_manager;
        value.peripheral = retained_peripheral;
        value.write_characteristic = retained_characteristic;
    });
    if installed.is_none() {
        for object in [
            retained_manager,
            retained_peripheral,
            retained_characteristic,
        ] {
            objc_release(object);
        }
        for object in [peripheral, characteristic, manager] {
            objc_release(object);
        }
        cleanup_unregistered_state(&state);
        drop(registration);
        return Err("write fixture callback state was borrowed".to_string());
    }
    let delegate = match create_delegate(registration.as_ptr()) {
        Ok(delegate) if delegate != NIL => delegate,
        Ok(_) => {
            cleanup_unregistered_state(&state);
            for object in [peripheral, characteristic, manager] {
                objc_release(object);
            }
            drop(registration);
            return Err("write fixture delegate is nil".to_string());
        }
        Err(error) => {
            cleanup_unregistered_state(&state);
            for object in [peripheral, characteristic, manager] {
                objc_release(object);
            }
            drop(registration);
            return Err(format!("write fixture delegate failed: {error:?}"));
        }
    };
    WRITE_TEST_DELEGATE.with(|slot| slot.set(delegate));
    WRITE_TEST_SENDS.with(|sends| sends.set(0));
    WRITE_TEST_STATE.with(|slot| *slot.borrow_mut() = Some(Rc::downgrade(&state)));
    let link = MacosCoreBluetoothBleLink {
        delegate,
        state: Rc::clone(&state),
        registration: Some(registration),
    };
    Ok((link, peripheral, characteristic, manager, state))
}

#[cfg(feature = "macos-no-radio-tests")]
fn run_write_completion_tests() -> Result<(), String> {
    unsafe {
        let _tls_reset = TestTlsReset;
        let _pool = AutoreleasePool::new()?;
        let string_class = objc_getClass(c_string("NSString").as_ptr()) as Id;
        let domain_name = CString::new("BVMS58WriteCompletion").unwrap();
        let domain = msg!(string_class, "stringWithUTF8String:", domain_name.as_ptr());
        let foreign_error = msg!(
            objc_getClass(c_string("NSError").as_ptr()) as Id,
            "errorWithDomain:code:userInfo:",
            domain,
            7isize,
            NIL
        );
        if foreign_error == NIL {
            return Err("could not create synthetic write NSError".to_string());
        }
        WRITE_TEST_ERROR.with(|slot| slot.set(foreign_error));

        // Public A times out after one synthetic send. B cannot overtake it;
        // a late success drains A, and the next public write completes.
        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        WRITE_TEST_MODE.with(|mode| mode.set(0));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[1])
            != Err(BluetoothTransportError::Link)
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
        {
            return Err("public timed-out write A did not send exactly once".to_string());
        }
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[2])
            != Err(BluetoothTransportError::Link)
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
        {
            return Err("public write B overtook abandoned write A".to_string());
        }
        let dispatch: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        let disconnect: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        let wrong_peripheral = msg!(objc_getClass(c_string("NSObject").as_ptr()) as Id, "new");
        let wrong_characteristic = msg!(objc_getClass(c_string("NSObject").as_ptr()) as Id, "new");
        let abandoned_id = state.write_flight.callback_id();
        dispatch(
            link.delegate,
            sel("peripheral:didWriteValueForCharacteristic:error:"),
            wrong_peripheral,
            characteristic,
            foreign_error,
        );
        dispatch(
            link.delegate,
            sel("peripheral:didWriteValueForCharacteristic:error:"),
            peripheral,
            wrong_characteristic,
            foreign_error,
        );
        if state.write_flight.callback_id() != abandoned_id
            || state
                .with(|value| value.error_message.is_some())
                .unwrap_or(true)
        {
            return Err("unselected write callback changed link state".to_string());
        }
        disconnect(
            link.delegate,
            sel("centralManager:didDisconnectPeripheral:error:"),
            manager,
            peripheral,
            NIL,
        );
        let waiting = state.write_flight.callback_id();
        if waiting.is_none() {
            return Err("nil disconnect was misclassified as a write completion".to_string());
        }
        disconnect(
            link.delegate,
            sel("centralManager:didDisconnectPeripheral:error:"),
            manager,
            peripheral,
            foreign_error,
        );
        if state.write_flight.callback_id() != waiting {
            return Err("error disconnect was misclassified as a write completion".to_string());
        }
        let disconnect_error = state
            .with(|value| value.error_message.clone())
            .unwrap_or(None);
        dispatch(
            link.delegate,
            sel("peripheral:didWriteValueForCharacteristic:error:"),
            peripheral,
            characteristic,
            NIL,
        );
        if !state.write_flight.is_idle() {
            return Err("late success did not drain the abandoned flight".to_string());
        }
        dispatch(
            link.delegate,
            sel("peripheral:didWriteValueForCharacteristic:error:"),
            peripheral,
            characteristic,
            foreign_error,
        );
        if !state.write_flight.is_idle()
            || state
                .with(|value| value.error_message.clone())
                .unwrap_or(None)
                != disconnect_error
        {
            return Err(
                "duplicate no-flight callback changed latched disconnect error".to_string(),
            );
        }
        WRITE_TEST_MODE.with(|mode| mode.set(1));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[3])
            != Err(BluetoothTransportError::Link)
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
        {
            return Err("disconnect error did not stop the next send".to_string());
        }
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[4]) != Ok(())
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 2
        {
            return Err("fresh write after late success did not complete".to_string());
        }
        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);

        let (mut old_link, old_peripheral, old_characteristic, old_manager, old_state) =
            new_write_test_link()?;
        WRITE_TEST_MODE.with(|mode| mode.set(0));
        if old_link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[9])
            != Err(BluetoothTransportError::Link)
            || old_state.write_flight.callback_id().is_none()
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
        {
            return Err("old link did not time out with a pending native write".to_string());
        }
        let old_delegate = retain(old_link.delegate);
        drop(old_link);
        if !registered_state(old_delegate).is_null() || !old_state.write_flight.is_idle() {
            return Err("old link did not detach and invalidate before reopening".to_string());
        }
        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        WRITE_TEST_SENDS.with(|sends| sends.set(0));
        WRITE_TEST_MODE.with(|mode| mode.set(0));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[11])
            != Err(BluetoothTransportError::Link)
        {
            return Err("reopened link did not establish its pending write".to_string());
        }
        let Some(reopened_flight) = state.write_flight.callback_id() else {
            return Err("reopened write has no active native flight".to_string());
        };
        dispatch(
            old_delegate,
            sel("peripheral:didWriteValueForCharacteristic:error:"),
            old_peripheral,
            old_characteristic,
            foreign_error,
        );
        if state.write_flight.callback_id() != Some(reopened_flight)
            || state
                .with(|value| value.error_message.is_some())
                .unwrap_or(true)
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
        {
            return Err("old delegate callback changed reopened link state".to_string());
        }
        dispatch(
            link.delegate,
            sel("peripheral:didWriteValueForCharacteristic:error:"),
            peripheral,
            characteristic,
            NIL,
        );
        if !state.write_flight.is_idle() {
            return Err("current reopened flight did not drain".to_string());
        }
        drop(link);
        objc_release(old_delegate);
        objc_release(old_peripheral);
        objc_release(old_characteristic);
        objc_release(old_manager);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);

        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        WRITE_TEST_MODE.with(|mode| mode.set(3));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[10]) != Ok(())
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
            || !state.write_flight.is_idle()
            || state
                .with(|value| value.error_message.is_some())
                .unwrap_or(true)
        {
            return Err("duplicate completion replaced the completed write result".to_string());
        }
        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);
        objc_release(wrong_peripheral);
        objc_release(wrong_characteristic);

        // A late failure is also consumed by abandoned A and cannot leak to
        // the next write. A current failure returns Link before readiness.
        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        WRITE_TEST_MODE.with(|mode| mode.set(0));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[4])
            != Err(BluetoothTransportError::Link)
        {
            return Err("late-error fixture write did not time out".to_string());
        }
        dispatch(
            link.delegate,
            sel("peripheral:didWriteValueForCharacteristic:error:"),
            peripheral,
            characteristic,
            foreign_error,
        );
        if !state.write_flight.is_idle()
            || state
                .with(|value| value.error_message.is_some())
                .unwrap_or(true)
        {
            return Err("late failure leaked beyond abandoned write A".to_string());
        }
        let queued = state.with_mut(|value| {
            let reservation = value.notifications.reserve(1)?;
            value.notifications.commit(reservation, vec![0x5a])
        });
        if queued != Some(Ok(())) {
            return Err("could not queue the public-read late-error witness".to_string());
        }
        let mut read = [0u8; 1];
        if link.read_notification("6e400003-b5a3-f393-e0a9-e50e24dcca9e", &mut read) != Ok(1)
            || read != [0x5a]
        {
            return Err("late write failure leaked into a ready public read".to_string());
        }
        WRITE_TEST_MODE.with(|mode| mode.set(1));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[5]) != Ok(()) {
            return Err("fresh write after late failure did not complete".to_string());
        }
        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);

        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        WRITE_TEST_ERROR.with(|slot| slot.set(foreign_error));
        WRITE_TEST_MODE.with(|mode| mode.set(2));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[6])
            != Err(BluetoothTransportError::Link)
            || state
                .with(|value| value.error_message.is_some())
                .unwrap_or(true)
        {
            return Err("current NSError write failure was not privately owned".to_string());
        }
        let hostile_error = synthetic_write_error()?;
        WRITE_TEST_ERROR.with(|slot| slot.set(hostile_error));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[7])
            != Err(BluetoothTransportError::Link)
            || WRITE_TEST_DESCRIPTION_CALLS.with(std::cell::Cell::get) != 0
        {
            return Err("write failure called hostile localizedDescription".to_string());
        }
        WRITE_TEST_MODE.with(|mode| mode.set(1));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[8]) != Ok(()) {
            return Err("current failure leaked into the next operation".to_string());
        }
        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);
        objc_release(hostile_error);

        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        let _ = state.with_mut(|value| value.set_error("pre-existing callback error".to_string()));
        WRITE_TEST_MODE.with(|mode| mode.set(1));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[8])
            != Err(BluetoothTransportError::Link)
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 0
        {
            return Err("pre-existing callback error did not stop the native send".to_string());
        }
        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);

        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        let counted = msg!(synthetic_counted_characteristic_class()? as Id, "new");
        let replacement = msg!(objc_getClass(c_string("NSObject").as_ptr()) as Id, "new");
        if counted == NIL || replacement == NIL {
            objc_release(counted);
            objc_release(replacement);
            return Err("could not create identity-only retain-reentry fixture values".to_string());
        }
        let owned_counted = retain(counted);
        let old = state
            .with_mut(|value| std::mem::replace(&mut value.write_characteristic, owned_counted))
            .ok_or_else(|| "identity-only fixture state was borrowed".to_string())?;
        objc_release(old);
        WRITE_TEST_CHARACTERISTIC_RETAINS.with(|counter| counter.set(0));
        WRITE_TEST_DATA_ALLOCATIONS.with(|count| count.set(0));
        WRITE_TEST_REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(replacement));
        WRITE_TEST_REPLACE_ON_RETAIN.with(|flag| flag.set(true));
        WRITE_TEST_OVERFLOW_ON_RETAIN.with(|flag| flag.set(false));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[12])
            != Err(BluetoothTransportError::Link)
            || WRITE_TEST_CHARACTERISTIC_RETAINS.with(std::cell::Cell::get) != 0
            || WRITE_TEST_DATA_ALLOCATIONS.with(std::cell::Cell::get) != 0
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 0
            || !state
                .with(|value| value.write_characteristic == replacement)
                .unwrap_or(false)
        {
            return Err(
                "identity-only retain reentry did not stop before stale characteristic retain or NSData allocation"
                    .to_string(),
            );
        }
        WRITE_TEST_REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(NIL));
        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);
        objc_release(counted);
        objc_release(replacement);

        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        WRITE_TEST_MODE.with(|mode| mode.set(1));
        WRITE_TEST_OVERFLOW_AFTER_CALLBACK.with(|overflow| overflow.set(true));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[9])
            != Err(BluetoothTransportError::FrameTooLarge)
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
            || !state.write_flight.is_idle()
        {
            return Err("terminal queue overflow did not outrank ready write success".to_string());
        }
        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);

        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        let counted = msg!(synthetic_counted_characteristic_class()? as Id, "new");
        let replacement = msg!(objc_getClass(c_string("NSObject").as_ptr()) as Id, "new");
        if counted == NIL || replacement == NIL {
            objc_release(counted);
            objc_release(replacement);
            return Err("could not create retain-reentry fixture values".to_string());
        }
        let owned_counted = retain(counted);
        let old = state
            .with_mut(|value| std::mem::replace(&mut value.write_characteristic, owned_counted))
            .ok_or_else(|| "retain-reentry fixture state was borrowed".to_string())?;
        objc_release(old);
        WRITE_TEST_CHARACTERISTIC_RETAINS.with(|counter| counter.set(0));
        WRITE_TEST_REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(replacement));
        WRITE_TEST_REPLACE_ON_RETAIN.with(|flag| flag.set(true));
        WRITE_TEST_DATA_ALLOCATIONS.with(|count| count.set(0));
        WRITE_TEST_OVERFLOW_ON_RETAIN.with(|flag| flag.set(true));
        if link.write_characteristic("6e400002-b5a3-f393-e0a9-e50e24dcca9e", &[12])
            != Err(BluetoothTransportError::FrameTooLarge)
            || WRITE_TEST_CHARACTERISTIC_RETAINS.with(std::cell::Cell::get) != 0
            || WRITE_TEST_DATA_ALLOCATIONS.with(std::cell::Cell::get) != 0
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 0
            || !state
                .with(|value| value.write_characteristic == replacement)
                .unwrap_or(false)
        {
            return Err(
                "terminal overflow after peripheral retain did not win before stale characteristic retain or NSData allocation"
                    .to_string(),
            );
        }
        WRITE_TEST_REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(NIL));
        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);
        objc_release(counted);
        objc_release(replacement);

        Ok(())
    }
}

/// Runs the exact public waiter sequence used by the persistent source mutant.
///
/// This entry point is intentionally separate from the broader no-radio suite:
/// the controller runs it once against clean source and once against a source
/// copy with only the timeout-abandonment transition removed. Its named error
/// is the semantic discriminator for that mutation.
#[cfg(feature = "macos-no-radio-tests")]
pub fn run_deadline_exit_control() -> Result<(), String> {
    unsafe {
        let _tls_reset = TestTlsReset;
        let _pool = AutoreleasePool::new()?;
        let (mut link, peripheral, characteristic, manager, state) = new_write_test_link()?;
        WRITE_TEST_MODE.with(|mode| mode.set(0));
        let uuid = "6e400002-b5a3-f393-e0a9-e50e24dcca9e";

        if link.write_characteristic(uuid, &[1]) != Err(BluetoothTransportError::Link)
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
            || state.write_flight.callback_id().is_none()
        {
            return Err("public timed-out write A did not send once and retain its flight".into());
        }
        if link.write_characteristic(uuid, &[2]) != Err(BluetoothTransportError::Link)
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 1
        {
            return Err("public write B was not refused while A was outstanding".into());
        }

        let dispatch: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        dispatch(
            link.delegate,
            sel("peripheral:didWriteValueForCharacteristic:error:"),
            peripheral,
            characteristic,
            NIL,
        );
        if !state.write_flight.is_idle() {
            return Err("late success did not drain the abandoned flight".into());
        }

        WRITE_TEST_MODE.with(|mode| mode.set(1));
        if link.write_characteristic(uuid, &[3]) != Ok(())
            || WRITE_TEST_SENDS.with(std::cell::Cell::get) != 2
            || !state.write_flight.is_idle()
        {
            return Err("fresh public write B did not complete after A drained".into());
        }

        drop(link);
        objc_release(peripheral);
        objc_release(characteristic);
        objc_release(manager);
        Ok(())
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
    static NESTED_DROP_DELEGATE_WEAK_SLOT: std::cell::Cell<*mut Id> = const { std::cell::Cell::new(ptr::null_mut()) };
    static NESTED_DROP_DELEGATE_SURVIVED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static REENTRY_STATE: RefCell<Option<Weak<SharedCoreBluetoothState>>> = const { RefCell::new(None) };
    static REPLACEMENT_CHARACTERISTIC: std::cell::Cell<Id> = const { std::cell::Cell::new(NIL) };
    static DISPATCH_PROBE_CALLS: RefCell<Vec<(usize, usize, [usize; 3])>> = const { RefCell::new(Vec::new()) };
    static SYNTHETIC_CHARACTERISTICS_ARRAY: std::cell::Cell<Id> = const { std::cell::Cell::new(NIL) };
    static WRITE_TEST_DELEGATE: std::cell::Cell<Id> = const { std::cell::Cell::new(NIL) };
    static WRITE_TEST_MODE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static WRITE_TEST_SENDS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static WRITE_TEST_ERROR: std::cell::Cell<Id> = const { std::cell::Cell::new(NIL) };
    static WRITE_TEST_DESCRIPTION_CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static WRITE_TEST_OVERFLOW_AFTER_CALLBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WRITE_TEST_STATE: RefCell<Option<Weak<SharedCoreBluetoothState>>> = const { RefCell::new(None) };
    static WRITE_TEST_REPLACE_ON_RETAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WRITE_TEST_OVERFLOW_ON_RETAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WRITE_TEST_REPLACEMENT_CHARACTERISTIC: std::cell::Cell<Id> = const { std::cell::Cell::new(NIL) };
    static WRITE_TEST_CHARACTERISTIC_RETAINS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static WRITE_TEST_DATA_ALLOCATIONS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(feature = "macos-no-radio-tests")]
#[repr(C)]
struct TestObjcSuper {
    receiver: Id,
    super_class: ClassPtr,
}

#[cfg(feature = "macos-no-radio-tests")]
static SYNTHETIC_WRITE_PERIPHERAL_CLASS: OnceLock<usize> = OnceLock::new();

#[cfg(feature = "macos-no-radio-tests")]
struct WeakObserver {
    // libobjc may write nil into this slot asynchronously when the observed
    // object is deallocated. Keep its address stable and avoid creating any
    // Rust references to the memory while the weak registration is active.
    slot: *mut Id,
}

#[cfg(feature = "macos-no-radio-tests")]
impl WeakObserver {
    unsafe fn new(value: Id) -> Result<Self, String> {
        let slot = Box::into_raw(Box::new(NIL));
        if objc_initWeak(slot, value) != value {
            objc_destroyWeak(slot);
            drop(Box::from_raw(slot));
            return Err("could not initialize Objective-C weak observer".to_string());
        }
        Ok(Self { slot })
    }

    fn location(&self) -> *mut Id {
        self.slot
    }

    unsafe fn is_alive(&self) -> bool {
        let retained = objc_loadWeakRetained(self.location());
        if retained == NIL {
            false
        } else {
            objc_release(retained);
            true
        }
    }
}

#[cfg(feature = "macos-no-radio-tests")]
impl Drop for WeakObserver {
    fn drop(&mut self) {
        let location = self.location();
        NESTED_DROP_DELEGATE_WEAK_SLOT.with(|slot| {
            if slot.get() == location {
                slot.set(ptr::null_mut());
            }
        });
        unsafe {
            objc_destroyWeak(location);
            drop(Box::from_raw(location));
        }
    }
}

#[cfg(feature = "macos-no-radio-tests")]
struct TestTlsReset;

#[cfg(feature = "macos-no-radio-tests")]
impl Drop for TestTlsReset {
    fn drop(&mut self) {
        NESTED_DROP_DELEGATE_WEAK_SLOT.with(|slot| slot.set(ptr::null_mut()));
        drop(NESTED_DROP_LINK.with(|slot| slot.borrow_mut().take()));
        NESTED_DROP_STATE.with(|slot| *slot.borrow_mut() = None);
        NESTED_DROP_OWNER_SURVIVED.with(|flag| flag.set(false));
        NESTED_DROP_DELEGATE_SURVIVED.with(|flag| flag.set(false));
        REENTRY_STATE.with(|slot| *slot.borrow_mut() = None);
        REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(NIL));
        DISPATCH_PROBE_CALLS.with(|calls| calls.borrow_mut().clear());
        SYNTHETIC_CHARACTERISTICS_ARRAY.with(|slot| slot.set(NIL));
        WRITE_TEST_DELEGATE.with(|slot| slot.set(NIL));
        WRITE_TEST_MODE.with(|slot| slot.set(0));
        WRITE_TEST_SENDS.with(|slot| slot.set(0));
        WRITE_TEST_ERROR.with(|slot| slot.set(NIL));
        WRITE_TEST_DESCRIPTION_CALLS.with(|calls| calls.set(0));
        WRITE_TEST_OVERFLOW_AFTER_CALLBACK.with(|overflow| overflow.set(false));
        WRITE_TEST_STATE.with(|state| *state.borrow_mut() = None);
        WRITE_TEST_REPLACE_ON_RETAIN.with(|flag| flag.set(false));
        WRITE_TEST_OVERFLOW_ON_RETAIN.with(|flag| flag.set(false));
        WRITE_TEST_REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(NIL));
        WRITE_TEST_CHARACTERISTIC_RETAINS.with(|counter| counter.set(0));
        WRITE_TEST_DATA_ALLOCATIONS.with(|counter| counter.set(0));
    }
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
    NESTED_DROP_DELEGATE_WEAK_SLOT.with(|slot| {
        let weak = slot.get();
        if !weak.is_null() {
            let retained = unsafe { objc_loadWeakRetained(weak) };
            NESTED_DROP_DELEGATE_SURVIVED.with(|flag| flag.set(retained != NIL));
            if retained != NIL {
                unsafe { objc_release(retained) };
            }
        }
    });
    NESTED_DROP_BYTES.as_ptr().cast()
}

#[cfg(feature = "macos-no-radio-tests")]
fn replace_notify_characteristic_for_test() {
    let replacement = REPLACEMENT_CHARACTERISTIC.with(std::cell::Cell::get);
    if replacement == NIL {
        return;
    }
    let state = REENTRY_STATE.with(|slot| slot.borrow().as_ref().and_then(Weak::upgrade));
    let Some(state) = state else { return };
    unsafe {
        let retained = retain(replacement);
        if retained == NIL {
            return;
        }
        let old =
            state.with_mut(|value| std::mem::replace(&mut value.notify_characteristic, retained));
        if let Some(old) = old {
            objc_release(old);
        } else {
            objc_release(retained);
        }
    }
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn replacing_data_bytes(_this: Id, _cmd: Sel) -> *const c_void {
    replace_notify_characteristic_for_test();
    NESTED_DROP_BYTES.as_ptr().cast()
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn replacing_error_description(_this: Id, _cmd: Sel) -> Id {
    replace_notify_characteristic_for_test();
    unsafe {
        let string_class = objc_getClass(c_string("NSString").as_ptr()) as Id;
        let text = c_string("synthetic error");
        msg!(string_class, "stringWithUTF8String:", text.as_ptr())
    }
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn register_test_method(
    class: ClassPtr,
    selector: &str,
    implementation: *const c_void,
    encoding: &str,
) -> Result<(), String> {
    if objc_bool_to_rust(class_addMethod(
        class,
        sel(selector),
        implementation,
        c_string(encoding).as_ptr(),
    )) {
        Ok(())
    } else {
        Err(format!("could not install synthetic selector {selector}"))
    }
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn ensure_reentrant_data_class(
    class_name: &str,
    method: *const c_void,
) -> Result<ClassPtr, String> {
    let name = c_string(class_name);
    let existing = objc_getClass(name.as_ptr());
    if !existing.is_null() {
        return Ok(existing);
    }
    let superclass = objc_getClass(c_string("NSData").as_ptr());
    let class = objc_allocateClassPair(superclass, name.as_ptr(), 0);
    if class.is_null() {
        return Err("could not allocate synthetic NSData subclass".to_string());
    }
    for (selector, implementation, encoding) in [
        ("init", synthetic_data_init as *const c_void, "@@:"),
        ("length", synthetic_data_length as *const c_void, "Q@:"),
        ("bytes", method, "^v@:"),
        (
            "copyWithZone:",
            synthetic_data_copy as *const c_void,
            "@@:^v",
        ),
    ] {
        if let Err(error) = register_test_method(class, selector, implementation, encoding) {
            objc_disposeClassPair(class);
            return Err(error);
        }
    }
    objc_registerClassPair(class);
    Ok(class)
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_data_init(this: Id, _cmd: Sel) -> Id {
    this
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_data_length(_this: Id, _cmd: Sel) -> usize {
    NESTED_DROP_BYTES.len()
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_data_copy(this: Id, _cmd: Sel, _zone: *mut c_void) -> Id {
    unsafe { retain(this) }
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn new_reentrant_data(method: *const c_void) -> Result<Id, String> {
    let class = ensure_reentrant_data_class("BVMS53SyntheticDataDrop_v2", method)?;
    let data = msg!(class as Id, "new");
    if data == NIL {
        Err("could not instantiate synthetic NSData".to_string())
    } else {
        Ok(data)
    }
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn new_replacing_data() -> Result<Id, String> {
    let class = ensure_reentrant_data_class(
        "BVMS53SyntheticDataReplace_v1",
        replacing_data_bytes as *const c_void,
    )?;
    let data = msg!(class as Id, "new");
    if data == NIL {
        Err("could not instantiate replacement NSData".to_string())
    } else {
        Ok(data)
    }
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn new_replacing_error() -> Result<Id, String> {
    let name = c_string("BVMS53SyntheticError_v1");
    let class = objc_getClass(name.as_ptr());
    let class = if !class.is_null() {
        class
    } else {
        let superclass = objc_getClass(c_string("NSObject").as_ptr());
        let class = objc_allocateClassPair(superclass, name.as_ptr(), 0);
        if class.is_null() {
            return Err("could not allocate replacement NSError class".to_string());
        }
        if let Err(error) = register_test_method(
            class,
            "localizedDescription",
            replacing_error_description as *const c_void,
            "@@:",
        ) {
            objc_disposeClassPair(class);
            return Err(error);
        }
        objc_registerClassPair(class);
        class
    };
    let error = msg!(class as Id, "new");
    if error == NIL {
        Err("could not instantiate replacement error".to_string())
    } else {
        Ok(error)
    }
}

#[cfg(feature = "macos-no-radio-tests")]
fn record_dispatch_probe(kind: usize, selector: Sel, args: [usize; 3]) {
    DISPATCH_PROBE_CALLS.with(|calls| {
        calls.borrow_mut().push((kind, selector as usize, args));
    });
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn probe_stop_scan(_this: Id, cmd: Sel) {
    record_dispatch_probe(0, cmd, [0; 3]);
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn probe_one(_this: Id, cmd: Sel, first: Id) {
    record_dispatch_probe(1, cmd, [first as usize, 0, 0]);
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn probe_two(_this: Id, cmd: Sel, first: Id, second: Id) {
    record_dispatch_probe(2, cmd, [first as usize, second as usize, 0]);
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn probe_notify(_this: Id, cmd: Sel, flag: ObjcBool, object: Id) {
    record_dispatch_probe(
        3,
        cmd,
        [usize::from(objc_bool_to_rust(flag)), object as usize, 0],
    );
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn probe_write(_this: Id, cmd: Sel, data: Id, characteristic: Id, kind: isize) {
    record_dispatch_probe(
        4,
        cmd,
        [data as usize, characteristic as usize, kind as usize],
    );
}

#[cfg(target_arch = "x86_64")]
#[cfg(feature = "macos-no-radio-tests")]
const OBJC_BOOL_ENCODING: &str = "c";
#[cfg(target_arch = "aarch64")]
#[cfg(feature = "macos-no-radio-tests")]
const OBJC_BOOL_ENCODING: &str = "B";

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn new_void_dispatch_probe() -> Result<Id, String> {
    let name = c_string("BVMS53VoidDispatchProbe_v1");
    let class = objc_getClass(name.as_ptr());
    let class = if !class.is_null() {
        class
    } else {
        let superclass = objc_getClass(c_string("NSObject").as_ptr());
        let class = objc_allocateClassPair(superclass, name.as_ptr(), 0);
        if class.is_null() {
            return Err("could not allocate void dispatch probe".to_string());
        }
        let methods = [
            (
                "stopScan",
                probe_stop_scan as *const c_void,
                "v@:".to_string(),
            ),
            (
                "setDelegate:",
                probe_one as *const c_void,
                "v@:@".to_string(),
            ),
            (
                "cancelPeripheralConnection:",
                probe_one as *const c_void,
                "v@:@".to_string(),
            ),
            (
                "connectPeripheral:options:",
                probe_two as *const c_void,
                "v@:@@".to_string(),
            ),
            (
                "scanForPeripheralsWithServices:options:",
                probe_two as *const c_void,
                "v@:@@".to_string(),
            ),
            (
                "discoverServices:",
                probe_one as *const c_void,
                "v@:@".to_string(),
            ),
            (
                "discoverCharacteristics:forService:",
                probe_two as *const c_void,
                "v@:@@".to_string(),
            ),
            (
                "setNotifyValue:forCharacteristic:",
                probe_notify as *const c_void,
                format!("v@:{}@", OBJC_BOOL_ENCODING),
            ),
            (
                "writeValue:forCharacteristic:type:",
                probe_write as *const c_void,
                "v@:@@q".to_string(),
            ),
        ];
        for (selector, implementation, encoding) in methods {
            if let Err(error) = register_test_method(class, selector, implementation, &encoding) {
                objc_disposeClassPair(class);
                return Err(error);
            }
        }
        objc_registerClassPair(class);
        class
    };
    let probe = msg!(class as Id, "new");
    if probe == NIL {
        Err("could not instantiate void dispatch probe".to_string())
    } else {
        Ok(probe)
    }
}

#[cfg(feature = "macos-no-radio-tests")]
fn run_void_dispatch_wrapper_tests() -> Result<(), String> {
    unsafe {
        let _tls_reset = TestTlsReset;
        let _pool = AutoreleasePool::new()?;
        let probe = new_void_dispatch_probe()?;
        let object_class = objc_getClass(c_string("NSObject").as_ptr()) as Id;
        let first = msg!(object_class, "new");
        let second = msg!(object_class, "new");
        DISPATCH_PROBE_CALLS.with(|calls| calls.borrow_mut().clear());
        send_void0(probe, "stopScan");
        send_void_id(probe, "setDelegate:", first);
        send_void_id(probe, "cancelPeripheralConnection:", first);
        send_void_connect(probe, first);
        send_void_scan(probe, first);
        send_void_id(probe, "discoverServices:", first);
        send_void_discover_characteristics(probe, first, second);
        send_void_bool_id(probe, "setNotifyValue:forCharacteristic:", true, second);
        send_void_write_value(probe, first, second);
        let calls = DISPATCH_PROBE_CALLS.with(|calls| calls.borrow().clone());
        let expected = vec![
            (0, sel("stopScan") as usize, [0; 3]),
            (1, sel("setDelegate:") as usize, [first as usize, 0, 0]),
            (
                1,
                sel("cancelPeripheralConnection:") as usize,
                [first as usize, 0, 0],
            ),
            (
                2,
                sel("connectPeripheral:options:") as usize,
                [first as usize, 0, 0],
            ),
            (
                2,
                sel("scanForPeripheralsWithServices:options:") as usize,
                [first as usize, 0, 0],
            ),
            (1, sel("discoverServices:") as usize, [first as usize, 0, 0]),
            (
                2,
                sel("discoverCharacteristics:forService:") as usize,
                [first as usize, second as usize, 0],
            ),
            (
                3,
                sel("setNotifyValue:forCharacteristic:") as usize,
                [1, second as usize, 0],
            ),
            (
                4,
                sel("writeValue:forCharacteristic:type:") as usize,
                [first as usize, second as usize, 0],
            ),
        ];
        if calls != expected {
            return Err(format!(
                "void Objective-C wrapper ABI/arguments differed: {calls:?}"
            ));
        }
        let weak_probe = WeakObserver::new(probe)?;
        objc_release(probe);
        if weak_probe.is_alive() {
            return Err("typed release wrapper did not deallocate synthetic receiver".to_string());
        }
        for object in [first, second] {
            objc_release(object);
        }
        Ok(())
    }
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_powered_on_state(_this: Id, _cmd: Sel) -> isize {
    CB_MANAGER_STATE_POWERED_ON
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn new_synthetic_central() -> Result<Id, String> {
    let name = c_string("BVMS53SyntheticCentral_v1");
    let class = objc_getClass(name.as_ptr());
    let class = if !class.is_null() {
        class
    } else {
        let superclass = objc_getClass(c_string("NSObject").as_ptr());
        let class = objc_allocateClassPair(superclass, name.as_ptr(), 0);
        if class.is_null() {
            return Err("could not allocate synthetic central class".to_string());
        }
        if let Err(error) = register_test_method(
            class,
            "state",
            synthetic_powered_on_state as *const c_void,
            "q@:",
        ) {
            objc_disposeClassPair(class);
            return Err(error);
        }
        objc_registerClassPair(class);
        class
    };
    let central = msg!(class as Id, "new");
    if central == NIL {
        Err("could not instantiate synthetic central".to_string())
    } else {
        Ok(central)
    }
}

#[cfg(feature = "macos-no-radio-tests")]
fn run_wait_pump_selector_test() -> Result<(), String> {
    unsafe {
        let _tls_reset = TestTlsReset;
        let _pool = AutoreleasePool::new()?;
        let request = MacosCoreBluetoothBleOpenRequest {
            device: "run-loop-test-device".to_string(),
            service_uuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            write_characteristic_uuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            notify_characteristic_uuid: "6e400003-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
        };
        let state = Rc::new(SharedCoreBluetoothState::new(
            CoreBluetoothState::new(request, MacosCoreBluetoothTimeouts::default())
                .map_err(|error| format!("run-loop test state failed: {error:?}"))?,
        ));
        let registration = CallbackRegistration::new(&state);
        let delegate = create_delegate(registration.as_ptr())
            .map_err(|error| format!("run-loop test delegate failed: {error:?}"))?;
        let central = new_synthetic_central()?;
        let retained_central = retain(central);
        let _ = state.with_mut(|value| value.manager = retained_central);
        let mut link = MacosCoreBluetoothBleLink {
            delegate,
            state: Rc::clone(&state),
            registration: Some(registration),
        };
        // NSObject schedules this actual registered selector on the current
        // process-main run loop. The wait method below must pump it to ready.
        let schedule: unsafe extern "C" fn(Id, Sel, Sel, Id, f64) =
            std::mem::transmute(objc_msgSend as *const ());
        schedule(
            delegate,
            sel("performSelector:withObject:afterDelay:"),
            sel("centralManagerDidUpdateState:"),
            central,
            0.001,
        );
        link.wait_until(500, "synthetic selector did not fire", |value| {
            value.powered_on
        })
        .map_err(|error| format!("actual owner wait/pump failed: {error:?}"))?;
        if state.take_borrow_conflict() {
            return Err("owner wait/pump left a callback borrow conflict".to_string());
        }
        drop(link);
        objc_release(central);
        Ok(())
    }
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn make_test_characteristic(uuid: Id, data: Id) -> Result<Id, String> {
    let characteristic_class = objc_getClass(c_string("CBMutableCharacteristic").as_ptr()) as Id;
    let characteristic = msg!(
        msg!(characteristic_class, "alloc"),
        "initWithType:properties:value:permissions:",
        uuid,
        0x02usize,
        data,
        0x01usize
    );
    if characteristic == NIL {
        Err("could not create synthetic characteristic".to_string())
    } else {
        Ok(characteristic)
    }
}

#[cfg(feature = "macos-no-radio-tests")]
extern "C" fn synthetic_service_characteristics(_this: Id, _cmd: Sel) -> Id {
    SYNTHETIC_CHARACTERISTICS_ARRAY.with(std::cell::Cell::get)
}

#[cfg(feature = "macos-no-radio-tests")]
unsafe fn new_synthetic_service() -> Result<Id, String> {
    let name = c_string("BVMS53SyntheticService_v1");
    let class = objc_getClass(name.as_ptr());
    let class = if !class.is_null() {
        class
    } else {
        let superclass = objc_getClass(c_string("NSObject").as_ptr());
        let class = objc_allocateClassPair(superclass, name.as_ptr(), 0);
        if class.is_null() {
            return Err("could not allocate synthetic service class".to_string());
        }
        if let Err(error) = register_test_method(
            class,
            "characteristics",
            synthetic_service_characteristics as *const c_void,
            "@@:",
        ) {
            objc_disposeClassPair(class);
            return Err(error);
        }
        objc_registerClassPair(class);
        class
    };
    let service = msg!(class as Id, "new");
    if service == NIL {
        Err("could not instantiate synthetic service".to_string())
    } else {
        Ok(service)
    }
}

#[cfg(feature = "macos-no-radio-tests")]
fn run_missing_write_characteristic_test() -> Result<(), String> {
    unsafe {
        let _tls_reset = TestTlsReset;
        let _pool = AutoreleasePool::new()?;
        let request = MacosCoreBluetoothBleOpenRequest {
            device: "missing-write-test-device".to_string(),
            service_uuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            write_characteristic_uuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            notify_characteristic_uuid: "6e400003-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
        };
        let state = Rc::new(SharedCoreBluetoothState::new(
            CoreBluetoothState::new(request.clone(), MacosCoreBluetoothTimeouts::default())
                .map_err(|error| format!("missing-write state failed: {error:?}"))?,
        ));
        let registration = CallbackRegistration::new(&state);
        let object_class = objc_getClass(c_string("NSObject").as_ptr()) as Id;
        let peripheral = msg!(object_class, "new");
        let data = ns_data_with_bytes(&[0x33])
            .map_err(|error| format!("missing-write data setup failed: {error:?}"))?;
        let uuid = core_bluetooth_uuid(&request.notify_characteristic_uuid)
            .map_err(|error| format!("missing-write UUID setup failed: {error:?}"))?;
        let characteristic = make_test_characteristic(uuid, data)?;
        let array_class = objc_getClass(c_string("NSArray").as_ptr()) as Id;
        let array = msg!(
            msg!(array_class, "alloc"),
            "initWithObjects:count:",
            &characteristic as *const Id,
            1usize
        );
        if array == NIL {
            return Err("could not create owned characteristics array".to_string());
        }
        let weak_characteristic = WeakObserver::new(characteristic)?;
        let service = new_synthetic_service()?;
        SYNTHETIC_CHARACTERISTICS_ARRAY.with(|slot| slot.set(array));
        let retained_peripheral = retain(peripheral);
        let retained_service = retain(service);
        let _ = state.with_mut(|value| {
            value.peripheral = retained_peripheral;
            value.service = retained_service;
        });
        let delegate = create_delegate(registration.as_ptr())
            .map_err(|error| format!("missing-write delegate failed: {error:?}"))?;
        let link = MacosCoreBluetoothBleLink {
            delegate,
            state: Rc::clone(&state),
            registration: Some(registration),
        };
        objc_release(characteristic);

        let dispatch: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        dispatch(
            delegate,
            sel("peripheral:didDiscoverCharacteristicsForService:error:"),
            peripheral,
            service,
            NIL,
        );
        if state
            .with(|value| {
                value.write_characteristic != NIL
                    || value.notify_characteristic != NIL
                    || value.error_message.is_none()
            })
            .unwrap_or(true)
        {
            return Err("missing write characteristic was not rejected cleanly".to_string());
        }
        drop(link);
        SYNTHETIC_CHARACTERISTICS_ARRAY.with(|slot| slot.set(NIL));
        objc_release(array);
        if weak_characteristic.is_alive() {
            return Err("notify characteristic leaked on missing-write refusal".to_string());
        }
        for object in [peripheral, service, uuid, data] {
            objc_release(object);
        }
        Ok(())
    }
}

#[cfg(feature = "macos-no-radio-tests")]
fn run_partial_refusal_ownership_tests() -> Result<(), String> {
    unsafe {
        let _tls_reset = TestTlsReset;
        let _pool = AutoreleasePool::new()?;
        let request = MacosCoreBluetoothBleOpenRequest {
            device: "partial-refusal-test-device".to_string(),
            service_uuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            write_characteristic_uuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            notify_characteristic_uuid: "6e400003-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
        };
        let state = SharedCoreBluetoothState::new(
            CoreBluetoothState::new(request, MacosCoreBluetoothTimeouts::default())
                .map_err(|error| format!("partial-refusal state failed: {error:?}"))?,
        );
        let object_class = objc_getClass(c_string("NSObject").as_ptr()) as Id;

        let service = msg!(object_class, "new");
        let weak_service = WeakObserver::new(service)?;
        if install_service_if_array_ready(&state, service, NIL).is_some() {
            return Err("service was installed without its required array".to_string());
        }
        if weak_service.is_alive() {
            return Err("service refusal did not release its local +1".to_string());
        }

        let manager = msg!(object_class, "new");
        let weak_manager = WeakObserver::new(manager)?;
        let nested_result = state.with_mut(|_| try_install_manager(&state, manager));
        let Some(Err(manager)) = nested_result else {
            return Err("manager installation did not reject a borrow conflict".to_string());
        };
        objc_release(manager);
        if weak_manager.is_alive() {
            return Err("manager refusal did not release its local +1".to_string());
        }
        Ok(())
    }
}

#[cfg(feature = "macos-no-radio-tests")]
fn run_selected_identity_reentry_test() -> Result<(), String> {
    unsafe {
        let _tls_reset = TestTlsReset;
        let _pool = AutoreleasePool::new()?;
        let request = MacosCoreBluetoothBleOpenRequest {
            device: "identity-reentry-test-device".to_string(),
            service_uuid: "6e400001-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            write_characteristic_uuid: "6e400002-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
            notify_characteristic_uuid: "6e400003-b5a3-f393-e0a9-e50e24dcca9e".to_string(),
        };
        let mut state_value =
            CoreBluetoothState::new(request.clone(), MacosCoreBluetoothTimeouts::default())
                .map_err(|error| format!("identity test state failed: {error:?}"))?;
        state_value.notifications = NotificationQueue::new(NotificationQueueLimits {
            item_bytes: 2,
            queued_bytes: 2,
            items: 1,
        });
        let state = Rc::new(SharedCoreBluetoothState::new(state_value));
        let weak_state = Rc::downgrade(&state);
        let registration = CallbackRegistration::new(&state);
        let object_class = objc_getClass(c_string("NSObject").as_ptr()) as Id;
        let peripheral = msg!(object_class, "new");
        let uuid = core_bluetooth_uuid(&request.notify_characteristic_uuid)
            .map_err(|error| format!("identity UUID setup failed: {error:?}"))?;
        let data = new_replacing_data()?;
        let original = make_test_characteristic(uuid, data)?;
        let bytes_replacement = make_test_characteristic(uuid, data)?;
        let error_replacement = make_test_characteristic(uuid, data)?;
        if peripheral == NIL {
            return Err("could not create identity test peripheral".to_string());
        }
        let owned_peripheral = retain(peripheral);
        let owned_original = retain(original);
        let _ = state.with_mut(|value| {
            value.peripheral = owned_peripheral;
            value.notify_characteristic = owned_original;
        });
        let delegate = create_delegate(registration.as_ptr())
            .map_err(|error| format!("identity test delegate failed: {error:?}"))?;
        let link = MacosCoreBluetoothBleLink {
            delegate,
            state: Rc::clone(&state),
            registration: Some(registration),
        };
        REENTRY_STATE.with(|slot| *slot.borrow_mut() = Some(weak_state));
        REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(bytes_replacement));

        let dispatch: unsafe extern "C" fn(Id, Sel, Id, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        let selector = sel("peripheral:didUpdateValueForCharacteristic:error:");
        dispatch(delegate, selector, peripheral, original, NIL);
        if state
            .with(|value| value.notifications.has_items())
            .unwrap_or(true)
            || !state
                .with(|value| value.notify_characteristic == bytes_replacement)
                .unwrap_or(false)
        {
            return Err(
                "bytes reentry copied or committed for a replaced characteristic".to_string(),
            );
        }

        // A one-item queue makes a stranded Pending token observable: if the
        // stale callback failed to cancel, this valid replacement is rejected.
        REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(NIL));
        dispatch(delegate, selector, peripheral, bytes_replacement, NIL);
        let delivered = state
            .with_mut(|value| value.notifications.pop_front())
            .flatten();
        if delivered.as_deref() != Some(NESTED_DROP_BYTES.as_slice())
            || state
                .with(|value| value.notifications.terminal_error().is_some())
                .unwrap_or(true)
        {
            return Err("stale reservation prevented the next valid notification".to_string());
        }

        let restored = retain(original);
        let old = state
            .with_mut(|value| std::mem::replace(&mut value.notify_characteristic, restored))
            .ok_or_else(|| "identity test could not restore selected characteristic".to_string())?;
        objc_release(old);
        REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(error_replacement));
        let error = new_replacing_error()?;
        dispatch(delegate, selector, peripheral, original, error);
        if state
            .with(|value| {
                value.error_message.is_some() || value.notify_characteristic != error_replacement
            })
            .unwrap_or(true)
        {
            return Err(
                "localizedDescription reentry poisoned a replaced characteristic".to_string(),
            );
        }

        REENTRY_STATE.with(|slot| *slot.borrow_mut() = None);
        REPLACEMENT_CHARACTERISTIC.with(|slot| slot.set(NIL));
        drop(link);
        for object in [
            peripheral,
            original,
            bytes_replacement,
            error_replacement,
            uuid,
            data,
            error,
        ] {
            objc_release(object);
        }
        Ok(())
    }
}

#[cfg(feature = "macos-no-radio-tests")]
fn run_nested_drop_selector_test() -> Result<(), String> {
    unsafe {
        let _tls_reset = TestTlsReset;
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
        let owner = Rc::new(SharedCoreBluetoothState::new(value));
        let weak = Rc::downgrade(&owner);
        let registration = CallbackRegistration::new(&owner);

        let object_class = objc_getClass(c_string("NSObject").as_ptr()) as Id;
        let peripheral = msg!(object_class, "new");
        let notify_uuid = core_bluetooth_uuid(&request.notify_characteristic_uuid)
            .map_err(|error| format!("nested UUID setup failed: {error:?}"))?;
        let data = new_reentrant_data(nested_drop_data_bytes as *const c_void)?;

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
        // This zeroing weak slot observes the delegate without adding a
        // strong test-owned reference across the nested Drop.
        let delegate_weak = WeakObserver::new(delegate)?;
        NESTED_DROP_DELEGATE_WEAK_SLOT.with(|slot| slot.set(delegate_weak.location()));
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
        if !NESTED_DROP_DELEGATE_SURVIVED.with(std::cell::Cell::get) {
            return Err(
                "callback-local Objective-C retain did not survive nested Drop".to_string(),
            );
        }
        if weak.upgrade().is_some() {
            return Err("callback-local Rc was not released after selector return".to_string());
        }
        if delegate_weak.is_alive() {
            return Err("delegate remained alive after callback-local release".to_string());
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
