#[cfg(target_os = "macos")]
fn main() {
    if std::env::args().any(|argument| argument == "--deadline-exit-control") {
        match board_vm_bluetooth::macos_core_bluetooth::run_deadline_exit_control() {
            Ok(()) => {
                println!("BVMS58_DEADLINE_EXIT_CONTROL=PASS");
                return;
            }
            Err(error) if error == "late success did not drain the abandoned flight" => {
                println!(
                    "BVMS58_DEADLINE_EXIT_CONTROL=FAIL assertion=late success did not drain the abandoned flight"
                );
                std::process::exit(1);
            }
            Err(error) => {
                eprintln!("BVMS58 deadline-exit control setup failed: {error}");
                std::process::exit(2);
            }
        }
    }
    if std::env::args().any(|argument| argument == "--delegate-collision") {
        board_vm_bluetooth::macos_core_bluetooth::run_incompatible_delegate_collision_test()
            .unwrap_or_else(|error| panic!("delegate collision check failed: {error}"));
        return;
    }
    let collision = std::process::Command::new(
        std::env::current_exe().expect("test executable path should be available"),
    )
    .arg("--delegate-collision")
    .status()
    .expect("could not start isolated delegate collision process");
    assert!(collision.success(), "delegate collision subprocess failed");
    board_vm_bluetooth::macos_core_bluetooth::run_no_radio_tests()
        .unwrap_or_else(|error| panic!("no-radio CoreBluetooth check failed: {error}"));
    println!("macOS no-radio Objective-C selector checks passed");
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macOS no-radio Objective-C selector checks skipped on this target");
}
