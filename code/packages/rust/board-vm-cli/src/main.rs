use std::env;

use board_vm_cli::{
    format_onboard_led, list_pico_bootsel_mounts, list_ports, list_targets, parse_args,
    run_bootloader_reboot, run_eject_blink, run_esp_detect, run_esp_upload, run_pico_uf2_upload,
    run_repl, run_smoke, usage, write_eject_report, write_smoke_report, ChannelInput, CliCommand,
};
use board_vm_session::sim_link::is_sim_endpoint;

/// How often the simulated board's main loop turns while the prompt waits.
const IDLE_TICK: std::time::Duration = std::time::Duration::from_millis(500);

fn main() {
    match parse_args(env::args().skip(1)).and_then(run_command) {
        Ok(()) => {}
        Err(error) => {
            eprintln!("error: {error}\n\n{}", usage());
            std::process::exit(2);
        }
    }
}

fn run_command(command: CliCommand) -> Result<(), board_vm_cli::CliError> {
    match command {
        CliCommand::ListPorts => {
            for port in list_ports()? {
                println!("{}\t{:?}", port.port_name, port.port_type);
            }
            Ok(())
        }
        CliCommand::ListTargets => {
            for target in list_targets() {
                println!(
                    "{}\t{}\truntime={}\trust_target={}\tled={}\tpins={}\tcaps={}",
                    target.board_id,
                    target.display_name,
                    target.runtime_id,
                    target.rust_target,
                    format_onboard_led(target.onboard_led),
                    target.digital_pin_count,
                    target.capabilities.join(",")
                );
            }
            Ok(())
        }
        CliCommand::EspDetect(options) => {
            let detection = run_esp_detect(&options)?;
            println!(
                "esp chip={} isa={} rust_target={} chip_id={} magic={} api_version={}",
                detection.chip.name(),
                detection.instruction_set.name(),
                detection.rust_target_hint,
                format_optional_u32(detection.chip_id),
                format_optional_hex(detection.magic_value),
                format_optional_u32(detection.api_version)
            );
            Ok(())
        }
        CliCommand::EspUpload(options) => {
            let report = run_esp_upload(&options)?;
            println!(
                "esp-upload image={} offset=0x{:08X} bytes={} block_size={} blocks={} written={} md5={}",
                report.image,
                report.offset,
                report.image_size,
                report.block_size,
                report.block_count,
                report.written_size,
                format_optional_md5(report.md5_digest)
            );
            Ok(())
        }
        CliCommand::PicoUf2Upload(options) => {
            let report = run_pico_uf2_upload(&options)?;
            println!(
                "pico-uf2 image={} mount={} output={} bytes={}",
                report.image, report.mount, report.output, report.bytes
            );
            Ok(())
        }
        CliCommand::PicoUf2List => {
            for mount in list_pico_bootsel_mounts() {
                println!("pico-uf2 mount={mount}");
            }
            Ok(())
        }
        CliCommand::Smoke(options) => {
            let report = run_smoke(&options)?;
            let mut stdout = std::io::stdout();
            write_smoke_report(&mut stdout, &report)
        }
        CliCommand::Repl(options) => {
            let stdout = std::io::stdout();
            if !options.endpoint.as_deref().is_some_and(is_sim_endpoint) {
                return run_repl(&options, std::io::stdin().lock(), stdout.lock());
            }
            // The simulated board must go on while the prompt waits, so the
            // lines are read on a thread of their own.
            let (send, lines) = std::sync::mpsc::sync_channel(0);
            std::thread::spawn(move || {
                for line in std::io::stdin().lines() {
                    let line = line.map(|line| line + "\n");
                    if send.send(line).is_err() {
                        break;
                    }
                }
            });
            run_repl(&options, ChannelInput::new(lines, IDLE_TICK), stdout.lock())
        }
        CliCommand::BootloaderReboot(options) => {
            let report = run_bootloader_reboot(&options)?;
            println!(
                "bootloader-reboot transport={} {} timeout_ms={} board={} runtime={}",
                report.connection.transport,
                report.connection.label,
                report.connection.timeout_ms,
                report.hello.board_name,
                report.hello.runtime_name
            );
            Ok(())
        }
        CliCommand::EjectBlink(options) => {
            let report = run_eject_blink(&options)?;
            let mut stdout = std::io::stdout();
            write_eject_report(&mut stdout, &report)
        }
        CliCommand::Help => {
            println!("{}", usage());
            Ok(())
        }
    }
}

fn format_optional_u32(value: Option<u32>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "n/a".to_owned())
}

fn format_optional_hex(value: Option<u32>) -> String {
    value
        .map(|value| format!("0x{value:08X}"))
        .unwrap_or_else(|| "n/a".to_owned())
}

fn format_optional_md5(value: Option<[u8; 16]>) -> String {
    value
        .map(|digest| {
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        })
        .unwrap_or_else(|| "skipped".to_owned())
}
