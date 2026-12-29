#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
mod firmware {
    use board_vm_runtime::Runtime;
    use board_vm_uno_r4::UnoR4Board;
    use board_vm_uno_r4_firmware::constructors::board_vm_run_constructors;
    use board_vm_uno_r4_firmware::uno_r4_wifi_boot_clock as boot_clock;
    use board_vm_uno_r4_firmware::{
        run_ejected_boot_program_once, uno_r4_wifi_backend::UnoR4WifiLedBackend,
        EjectedFirmwareProgram, EJECTED_INSTRUCTION_BUDGET,
    };
    use panic_halt as _;

    #[cortex_m_rt::entry]
    fn main() -> ! {
        // SAFETY: first thing in main, once (#24278).
        unsafe { board_vm_run_constructors() };
        // Before the clock is read (#24266). There is no host to tell, so at a
        // wrong clock nothing is run and the LED blinks the fault.
        if boot_clock::check().is_err() {
            boot_clock::show_fault();
        }
        let backend = UnoR4WifiLedBackend::new();
        let board = UnoR4Board::wifi(backend);
        let mut runtime: Runtime<_, 16, 8> = Runtime::new(board);
        let program = EjectedFirmwareProgram::blink();

        loop {
            // A failed release with no host to retry it: the fault-stop hook
            // has undriven the pins; halt, starting no further run (BVM22).
            if let Err(error) =
                run_ejected_boot_program_once(&mut runtime, program, EJECTED_INSTRUCTION_BUDGET)
            {
                if error.must_halt() {
                    loop {
                        core::hint::spin_loop();
                    }
                }
            }
        }
    }
}

#[cfg(not(target_arch = "arm"))]
fn main() {}
