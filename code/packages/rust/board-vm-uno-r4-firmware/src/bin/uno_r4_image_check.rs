//! `uno-r4-image-check <elf>...`: fail unless every linked image can be
//! flashed and runs its constructors. See [`image_layout`] (#24278).
//!
//! [`image_layout`]: board_vm_uno_r4_firmware::image_layout

#![cfg_attr(target_arch = "arm", no_std)]
#![cfg_attr(target_arch = "arm", no_main)]

#[cfg(not(target_arch = "arm"))]
fn main() -> std::process::ExitCode {
    use board_vm_uno_r4_firmware::image_layout::check_image;
    use std::process::ExitCode;

    let paths: Vec<_> = std::env::args_os().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: uno-r4-image-check <elf>...");
        return ExitCode::from(2);
    }
    let mut code = ExitCode::SUCCESS;
    for path in paths {
        let name = std::path::Path::new(&path).display().to_string();
        match std::fs::read(&path).map(|elf| check_image(&elf)) {
            Ok(Ok(report)) => println!(
                "{name}: ok, {} byte binary, {} constructors",
                report.binary_bytes, report.constructors
            ),
            Ok(Err(fault)) => {
                eprintln!("{name}: {fault}");
                code = ExitCode::FAILURE;
            }
            Err(error) => {
                eprintln!("{name}: {error}");
                code = ExitCode::FAILURE;
            }
        }
    }
    code
}

#[cfg(target_arch = "arm")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}
