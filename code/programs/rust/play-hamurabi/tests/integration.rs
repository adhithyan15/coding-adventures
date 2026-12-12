//! Integration tests for `play-hamurabi` library and binary.

#![forbid(unsafe_code)]

use std::io::{Cursor, Write};
use std::process::{Command, Stdio};

use hamurabi::GameStatus;
use play_hamurabi::{
    demo_steward_order, help_text, parse_cli_args, parse_first_prompt_line, run_session, CliConfig,
    FirstPromptCommand, RunMode, SessionOutcome, DEFAULT_SEED,
};

#[test]
fn cli_flag_parsing_valid_cases() {
    let default_cfg = parse_cli_args([""; 0]).expect("empty args should succeed");
    assert_eq!(default_cfg.seed, DEFAULT_SEED);
    assert_eq!(default_cfg.mode, RunMode::Interactive);

    let demo_cfg = parse_cli_args(["--demo", "--seed", "42"]).expect("demo args should parse");
    assert_eq!(demo_cfg.seed, 42);
    assert_eq!(demo_cfg.mode, RunMode::Demo);

    let eq_seed = parse_cli_args(["--seed=1337", "--scripted"]).expect("--seed= should parse");
    assert_eq!(eq_seed.seed, 1337);
    assert_eq!(eq_seed.mode, RunMode::Scripted);

    let help_cfg = parse_cli_args(["--help"]).expect("--help should parse");
    assert_eq!(help_cfg.mode, RunMode::Help);

    let short_help = parse_cli_args(["-h"]).expect("-h should parse");
    assert_eq!(short_help.mode, RunMode::Help);
}

#[test]
fn demo_mode_completes_10_years_across_many_seeds() {
    for seed in [1_u64, 2, 42, 1337, 1968, 9999] {
        let cfg = CliConfig {
            seed,
            mode: RunMode::Demo,
        };
        let mut reader = Cursor::new(Vec::<u8>::new());
        let mut output = Vec::new();
        let outcome = run_session(&cfg, &mut reader, &mut output).expect("demo should succeed");
        let text = String::from_utf8(output).expect("demo output should be UTF-8");
        assert!(text.contains("HAMURABI (DEMO STEWARD"));
        match outcome {
            SessionOutcome::Completed(state) => {
                assert_ne!(state.status, GameStatus::Playing);
            }
            other => panic!("expected Completed, got {other:?}"),
        }
    }
}

#[test]
fn demo_steward_orders_are_always_valid_across_200_seeds() {
    for seed in 0..200_u64 {
        let mut state = hamurabi::new_game(seed);
        while state.status == GameStatus::Playing {
            let order = demo_steward_order(&state);
            hamurabi::validate_order(&state, &order).expect("steward order must be valid");
            state = hamurabi::step_year(&state, &order).expect("steward step must succeed");
        }
    }
}

#[test]
fn interactive_session_three_prompts_and_single_line_and_quit() {
    // Turn 1 via 3 prompts, Turn 2 via 1-line 3-tuple, Turn 3 quit.
    let input = b"0\n2000\n1000\n0 2060 1000\nquit\n";
    let mut reader = Cursor::new(&input[..]);
    let mut output = Vec::new();
    let cfg = CliConfig {
        seed: 2,
        mode: RunMode::Interactive,
    };

    let outcome = run_session(&cfg, &mut reader, &mut output).expect("session should succeed");
    match outcome {
        SessionOutcome::Quit(state) => {
            assert_eq!(state.year, 3);
        }
        other => panic!("expected Quit at year 3, got {other:?}"),
    }
    let out_str = String::from_utf8(output).expect("output should be UTF-8");
    assert!(out_str.contains("IN YEAR 2"));
    assert!(out_str.contains("IN YEAR 3"));
    assert!(out_str.contains("abdicated"));
}

#[test]
fn interactive_session_recovers_from_invalid_input_and_invalid_order() {
    // Invalid token, then valid buy-too-much order (rejected by hamurabi), then valid order, then q.
    let input = b"not_a_number\n500 0 0\n0 2000 1000\nq\n";
    let mut reader = Cursor::new(&input[..]);
    let mut output = Vec::new();
    let cfg = CliConfig {
        seed: 2,
        mode: RunMode::Interactive,
    };

    let outcome = run_session(&cfg, &mut reader, &mut output).expect("session should recover");
    assert!(matches!(outcome, SessionOutcome::Quit(s) if s.year == 2));
    let out_str = String::from_utf8(output).expect("UTF-8");
    assert!(out_str.contains("Invalid input"));
    assert!(out_str.contains("Hamurabi, think again!"));
}

#[test]
fn scripted_full_10_year_game_wins() {
    let mut state = hamurabi::new_game(2);
    let mut script = String::new();
    while state.status == GameStatus::Playing {
        let order = demo_steward_order(&state);
        script.push_str(&format!(
            "{} {} {}\n",
            order.acres_delta, order.bushels_to_feed, order.acres_to_plant
        ));
        state = hamurabi::step_year(&state, &order).expect("step");
    }

    let mut reader = Cursor::new(script.as_bytes());
    let mut output = Vec::new();
    let cfg = CliConfig {
        seed: 2,
        mode: RunMode::Scripted,
    };
    let outcome = run_session(&cfg, &mut reader, &mut output).expect("scripted win");
    match outcome {
        SessionOutcome::Completed(final_state) => {
            assert_eq!(final_state.year, 11);
            assert!(matches!(final_state.status, GameStatus::Won { .. }));
        }
        other => panic!("expected Completed, got {other:?}"),
    }
}

#[test]
fn parse_first_prompt_single_and_tuple() {
    assert_eq!(
        parse_first_prompt_line(" -25 ").expect("single negative"),
        FirstPromptCommand::AcresDelta(-25)
    );
    assert_eq!(
        parse_first_prompt_line("10 2000 500").expect("tuple"),
        FirstPromptCommand::FullOrder(hamurabi::TurnOrder {
            acres_delta: 10,
            bushels_to_feed: 2000,
            acres_to_plant: 500,
        })
    );
    assert_eq!(
        parse_first_prompt_line("QUIT").expect("quit"),
        FirstPromptCommand::Quit
    );
}

#[test]
fn binary_end_to_end_help_demo_and_piped_scripted() {
    let bin = env!("CARGO_BIN_EXE_play-hamurabi");

    let help_out = Command::new(bin)
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(help_out.status.success());
    let help_stdout = String::from_utf8_lossy(&help_out.stdout);
    assert_eq!(help_stdout, help_text());

    let demo_out = Command::new(bin)
        .args(["--demo", "--seed", "2"])
        .output()
        .expect("run --demo");
    assert!(demo_out.status.success());
    let demo_stdout = String::from_utf8_lossy(&demo_out.stdout);
    assert!(demo_stdout.contains("IN YOUR 10-YEAR TERM OF OFFICE"));

    let mut child = Command::new(bin)
        .args(["--scripted", "--seed", "2"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn --scripted");
    {
        let stdin = child.stdin.as_mut().expect("piped stdin");
        stdin
            .write_all(b"0 2000 1000\nquit\n")
            .expect("write scripted turns");
    }
    let scripted_out = child.wait_with_output().expect("wait --scripted");
    assert!(scripted_out.status.success());
    let scripted_stdout = String::from_utf8_lossy(&scripted_out.stdout);
    assert!(scripted_stdout.contains("IN YEAR 2"));
    assert!(scripted_stdout.contains("abdicated"));
}
