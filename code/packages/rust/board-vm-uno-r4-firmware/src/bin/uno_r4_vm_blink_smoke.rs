#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(target_arch = "arm")]
mod firmware {
    use board_vm_runtime::Runtime;
    use board_vm_uno_r4::UnoR4Board;
    use board_vm_uno_r4_firmware::{
        run_blink_smoke_once, uno_r4_wifi_backend::UnoR4WifiLedBackend, SMOKE_INSTRUCTION_BUDGET,
    };
    use panic_halt as _;

    #[cortex_m_rt::entry]
    fn main() -> ! {
        let backend = UnoR4WifiLedBackend::new();
        let board = UnoR4Board::wifi(backend);
        let mut runtime: Runtime<_, 16, 8> = Runtime::new(board);

        loop {
            // A failed release with no host to retry it: the fault-stop hook
            // has undriven the pins; halt, starting no further run (BVM22).
            if let Err(error) = run_blink_smoke_once(&mut runtime, SMOKE_INSTRUCTION_BUDGET) {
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
