//! Integration tests for `play-lunar-lander` library and binary.

#![forbid(unsafe_code)]

use std::io::{Cursor, Write};
use std::process::{Command, Stdio};

use lunar_lander::{new_flight, FlightStatus, LandingOutcome};
use play_lunar_lander::{
    help_text, parse_burn_prompt_line, parse_cli_args, render_hud, run_session, BurnPromptCommand,
    CliConfig, RunMode, SessionOutcome, DEFAULT_SEED,
};

#[test]
fn cli_flag_parsing_valid_cases() {
    let default_cfg = parse_cli_args([""; 0]).expect("empty args");
    assert_eq!(default_cfg.seed, DEFAULT_SEED);
    assert_eq!(default_cfg.mode, RunMode::Interactive);

    let demo_cfg = parse_cli_args(["--demo", "--seed", "77"]).expect("demo args");
    assert_eq!(demo_cfg.seed, 77);
    assert_eq!(demo_cfg.mode, RunMode::Demo);

    let auto_cfg = parse_cli_args(["--auto-land", "--seed=1969"]).expect("auto-land args");
    assert_eq!(auto_cfg.seed, 1969);
    assert_eq!(auto_cfg.mode, RunMode::Demo);

    let scripted_cfg = parse_cli_args(["--scripted"]).expect("scripted");
    assert_eq!(scripted_cfg.mode, RunMode::Scripted);

    let help_cfg = parse_cli_args(["--help"]).expect("help");
    assert_eq!(help_cfg.mode, RunMode::Help);
}

#[test]
fn hud_renders_exact_5x76_grid_via_paint_vm_ascii() {
    let state = new_flight();
    let hud = render_hud(&state, 0).expect("render HUD");
    let lines: Vec<&str> = hud.lines().collect();
    assert_eq!(lines.len(), 5, "HUD must be 5 lines tall");
    for (idx, line) in lines.iter().enumerate() {
        assert_eq!(
            line.chars().count(),
            76,
            "HUD line {idx} must be 76 characters wide"
        );
    }
    assert!(hud.contains("LUNAR LANDER TELEMETRY"));
    assert!(hud.contains("ALTITUDE:"));
    assert!(hud.contains("FUEL:"));
}

#[test]
fn demo_autopilot_achieves_perfect_landing() {
    let cfg = CliConfig {
        seed: 1969,
        mode: RunMode::Demo,
    };
    let mut reader = Cursor::new(Vec::<u8>::new());
    let mut output = Vec::new();
    let outcome = run_session(&cfg, &mut reader, &mut output).expect("demo should land");
    let out_str = String::from_utf8(output).expect("UTF-8");

    assert!(out_str.contains("LUNAR LANDER TELEMETRY"));
    assert!(out_str.contains("PERFECT"));
    match outcome {
        SessionOutcome::Landed(state) => {
            assert_eq!(state.status, FlightStatus::Landed(LandingOutcome::Perfect));
            assert_eq!(state.altitude_mft, 0);
            let impact = state.impact_velocity_mft_s.expect("impact velocity set");
            assert!(impact.unsigned_abs() <= 5_000);
        }
        other => panic!("expected Landed, got {other:?}"),
    }
}

#[test]
fn interactive_session_two_prompt_and_single_line_and_recovery() {
    // Invalid line, out-of-range burn rate, invalid 0s duration, valid 2-prompt turn, valid 1-line turn, quit.
    let input = b"bad\n250\n100\n0\n100\n5\n0 10\nquit\n";
    let mut reader = Cursor::new(&input[..]);
    let mut output = Vec::new();
    let cfg = CliConfig {
        seed: 42,
        mode: RunMode::Interactive,
    };

    let outcome = run_session(&cfg, &mut reader, &mut output).expect("interactive recovers");
    match outcome {
        SessionOutcome::Quit(state) => {
            assert_eq!(state.time_seconds, 15);
            assert_eq!(state.fuel_lbs, 16_000);
        }
        other => panic!("expected Quit at T+15s, got {other:?}"),
    }

    let text = String::from_utf8(output).expect("UTF-8");
    assert!(text.contains("Invalid input"));
    assert!(text.contains("burn rate must be <= 200"));
    assert!(text.contains("Command rejected"));
    assert!(text.contains("Mission aborted"));
}

#[test]
fn scripted_freefall_produces_crater_landing() {
    let input = b"0 10\n0 10\n0 10\n0 10\n";
    let mut reader = Cursor::new(&input[..]);
    let mut output = Vec::new();
    let cfg = CliConfig {
        seed: 1,
        mode: RunMode::Scripted,
    };

    let outcome = run_session(&cfg, &mut reader, &mut output).expect("scripted freefall");
    match outcome {
        SessionOutcome::Landed(state) => {
            assert_eq!(state.status, FlightStatus::Landed(LandingOutcome::Crater));
            assert_eq!(state.time_seconds, 39);
        }
        other => panic!("expected Landed(Crater), got {other:?}"),
    }
    let text = String::from_utf8(output).expect("UTF-8");
    assert!(text.contains("CRATER"));
}

#[test]
fn parse_burn_prompt_variants() {
    assert_eq!(
        parse_burn_prompt_line("150").expect("single"),
        BurnPromptCommand::BurnRateOnly(150)
    );
    assert_eq!(
        parse_burn_prompt_line("150 7").expect("pair"),
        BurnPromptCommand::FullCommand(lunar_lander::BurnCommand {
            burn_rate_lbs_s: 150,
            duration_seconds: 7,
        })
    );
    assert_eq!(
        parse_burn_prompt_line("exit").expect("exit"),
        BurnPromptCommand::Quit
    );
}

#[test]
fn binary_end_to_end_help_autoland_and_scripted() {
    let bin = env!("CARGO_BIN_EXE_play-lunar-lander");

    let help_out = Command::new(bin)
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(help_out.status.success());
    assert_eq!(String::from_utf8_lossy(&help_out.stdout), help_text());

    let demo_out = Command::new(bin)
        .args(["--auto-land", "--seed", "1969"])
        .output()
        .expect("run --auto-land");
    assert!(demo_out.status.success());
    let demo_stdout = String::from_utf8_lossy(&demo_out.stdout);
    assert!(demo_stdout.contains("PERFECT LANDING!"));

    let mut child = Command::new(bin)
        .args(["--scripted"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn --scripted");
    {
        let stdin = child.stdin.as_mut().expect("piped stdin");
        stdin
            .write_all(b"0 10\n0 10\n0 10\n0 10\n")
            .expect("write freefall commands");
    }
    let scripted_out = child.wait_with_output().expect("wait --scripted");
    assert!(scripted_out.status.success());
    let scripted_stdout = String::from_utf8_lossy(&scripted_out.stdout);
    assert!(scripted_stdout.contains("CRATER IMPACT!"));
}
