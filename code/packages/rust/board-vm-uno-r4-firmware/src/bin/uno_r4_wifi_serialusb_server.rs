#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
mod firmware {
    use board_vm_device::{DeviceStreamPoll, DEFAULT_BACKGROUND_INSTRUCTION_SLICE};
    use board_vm_runtime::{BoardHal, Level};
    use board_vm_uno_r4::UnoR4Board;
    use board_vm_uno_r4_firmware::constructors::board_vm_run_constructors;
    use board_vm_uno_r4_firmware::serial_usb_server::{
        serial_usb_endpoint, serve_serial_usb_available,
    };
    #[cfg(board_vm_uno_r4_arduino_usb_link)]
    use board_vm_uno_r4_firmware::uno_r4_core_clock::set_vendor_core_clock;
    #[cfg(not(board_vm_uno_r4_arduino_usb_link))]
    use board_vm_uno_r4_firmware::uno_r4_wifi_backend::UnoR4WifiLedBackend;
    #[cfg(board_vm_uno_r4_arduino_usb_link)]
    use board_vm_uno_r4_firmware::uno_r4_wifi_backend::UnoR4WifiPwmBackend as UnoR4WifiLedBackend;
    use board_vm_uno_r4_firmware::uno_r4_wifi_boot_clock as boot_clock;
    use board_vm_uno_r4_usb_cdc::UnoR4WifiSerialUsb;
    use panic_halt as _;

    const BOARD_NONCE: u32 = 0xB04D_1005;

    #[cortex_m_rt::entry]
    fn main() -> ! {
        // Before any call into the Arduino core or the FSP (#24262).
        #[cfg(board_vm_uno_r4_arduino_usb_link)]
        set_vendor_core_clock();
        // Wire, Wire1 and SPI are not usable before this.
        // SAFETY: first thing in main, once (#24278).
        unsafe { board_vm_run_constructors() };
        // Before the clock is read or a peripheral configured (#24266).
        let boot_clock = boot_clock::check();

        let mut backend = UnoR4WifiLedBackend::new();
        let mut usb = UnoR4WifiSerialUsb::serial_usb();
        usb.begin();

        backend.blink_pattern(3, 45, 65);
        let board = UnoR4Board::wifi(backend);
        let mut device = board.into_device(BOARD_NONCE);
        if let Err(fault) = boot_clock {
            device.refuse_runs(fault.reason());
        }
        let mut endpoint = serial_usb_endpoint(usb);

        loop {
            // An unfit board runs nothing, so D13 is free to say so.
            if boot_clock.is_err() {
                boot_clock::fault_led_step();
            }
            device.hal_mut().backend_mut().refresh_led_matrix_once();
            match serve_serial_usb_available(&mut endpoint, &mut device) {
                Ok(DeviceStreamPoll::Served(_)) => {
                    if device.take_bootloader_reboot_requested()
                        && device.hal_mut().reboot_to_bootloader().is_err()
                    {
                        let backend = device.hal_mut().backend_mut();
                        backend.blink_pattern(1, 160, 120);
                    }
                }
                Ok(DeviceStreamPoll::Idle) => {
                    if device
                        .poll_background(DEFAULT_BACKGROUND_INSTRUCTION_SLICE)
                        .is_err()
                    {
                        let backend = device.hal_mut().backend_mut();
                        backend.blink_pattern(1, 160, 120);
                    }
                }
                Err(_) => {
                    let backend = device.hal_mut().backend_mut();
                    backend.blink_pattern(1, 160, 120);
                }
            }
        }
    }

    #[allow(dead_code)]
    fn fault_loop(mut backend: UnoR4WifiLedBackend) -> ! {
        loop {
            backend.set_led(Level::High);
            backend.pause_ms(900);
            backend.set_led(Level::Low);
            backend.pause_ms(900);
        }
    }
}

#[cfg(not(target_arch = "arm"))]
fn main() {}
