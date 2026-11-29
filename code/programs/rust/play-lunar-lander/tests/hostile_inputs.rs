//! Hostile-input CLI, parser, and game-loop tests for `play-lunar-lander`.

#![forbid(unsafe_code)]

use std::io::{Cursor, Write};
use std::process::{Command, Stdio};

use play_lunar_lander::{
    parse_burn_prompt_line, parse_cli_args, parse_unsigned_u32_token, read_line_bounded,
    run_session, CliConfig, CliError, InputError, PlayLanderError, RunMode, SessionOutcome,
    MAX_INPUT_LINE_BYTES,
};

#[test]
fn hostile_cli_arguments_rejected_without_panic() {
    assert_eq!(parse_cli_args(["--seed"]), Err(CliError::MissingSeedValue));
    assert!(matches!(
        parse_cli_args(["--seed", "-42"]),
        Err(CliError::InvalidSeed(_))
    ));
    assert!(matches!(
        parse_cli_args(["--seed", "99999999999999999999999999"]),
        Err(CliError::InvalidSeed(_))
    ));
    assert_eq!(
        parse_cli_args(["--demo", "--scripted"]),
        Err(CliError::ConflictingModes)
    );
    assert_eq!(
        parse_cli_args(["--auto-land", "--scripted"]),
        Err(CliError::ConflictingModes)
    );
    assert_eq!(
        parse_cli_args(["--bogus"]),
        Err(CliError::UnknownFlag("--bogus".to_string()))
    );
    assert_eq!(
        parse_cli_args(["extra"]),
        Err(CliError::UnexpectedArgument("extra".to_string()))
    );
}

#[test]
fn hostile_integer_tokens_and_extremes_never_panic() {
    let hostile = [
        ("", InputError::EmptyInput),
        ("   ", InputError::EmptyInput),
        ("-1", InputError::NegativeValue),
        ("-9223372036854775808", InputError::NegativeValue),
        ("-abc", InputError::InvalidInteger),
        ("abc", InputError::InvalidInteger),
        ("12.5", InputError::InvalidInteger),
        ("12\x0034", InputError::InvalidInteger),
        (&i64::MAX.to_string(), InputError::OutOfRange),
        (&u64::MAX.to_string(), InputError::OutOfRange),
        ("4294967296", InputError::OutOfRange),
        ("999999999999999999999999999999", InputError::OutOfRange),
    ];

    for (raw, expected) in hostile {
        assert_eq!(
            parse_unsigned_u32_token(raw),
            Err(expected),
            "input: {raw:?}"
        );
    }

    assert_eq!(
        parse_burn_prompt_line("10 2 3"),
        Err(InputError::InvalidTokenCount)
    );
    assert_eq!(
        parse_burn_prompt_line("100 9223372036854775807"),
        Err(InputError::OutOfRange)
    );
}

#[test]
fn huge_lines_and_invalid_utf8_bounded_without_oom_or_panic() {
    let mut payload = vec![b'7'; MAX_INPUT_LINE_BYTES + 120_000];
    payload.push(b'\n');
    payload.extend_from_slice(b"100 5\n");

    let mut reader = Cursor::new(payload);
    assert_eq!(
        read_line_bounded(&mut reader, MAX_INPUT_LINE_BYTES),
        Err(InputError::LineTooLong)
    );
    assert_eq!(
        read_line_bounded(&mut reader, MAX_INPUT_LINE_BYTES),
        Ok(Some("100 5".to_string()))
    );

    let mut bad_utf8 = Cursor::new(b"\xff\xfe\xfd\n".as_slice());
    assert_eq!(
        read_line_bounded(&mut bad_utf8, MAX_INPUT_LINE_BYTES),
        Err(InputError::InvalidUtf8)
    );
}

#[test]
fn eof_mid_turn_never_panics_or_loops() {
    for truncated in [
        b"".as_slice(),
        b"100\n".as_slice(),
        b"junk\n100\n".as_slice(),
    ] {
        let mut reader = Cursor::new(truncated);
        let mut output = Vec::new();
        let cfg = CliConfig {
            seed: 1969,
            mode: RunMode::Interactive,
        };
        let outcome =
            run_session(&cfg, &mut reader, &mut output).expect("interactive EOF exits cleanly");
        assert!(matches!(outcome, SessionOutcome::Eof(_)));
    }

    let mut reader = Cursor::new(b"100\n".as_slice());
    let mut output = Vec::new();
    let cfg = CliConfig {
        seed: 1969,
        mode: RunMode::Scripted,
    };
    let err = run_session(&cfg, &mut reader, &mut output)
        .expect_err("scripted mid-turn EOF must return error");
    assert_eq!(
        err,
        PlayLanderError::UnexpectedEofMidTurn { time_seconds: 0 }
    );
}

#[test]
fn hostile_interactive_stream_storm_zero_panics() {
    let mut stream = Vec::new();
    stream.extend_from_slice(b"\n   \ngibberish\n-50\n9223372036854775807\n");
    stream.extend(std::iter::repeat_n(b'9', MAX_INPUT_LINE_BYTES * 4));
    stream.extend_from_slice(b"\n201 5\n100 0\n100 11\n100 9223372036854775807\nq\n");

    let mut reader = Cursor::new(stream);
    let mut output = Vec::new();
    let cfg = CliConfig {
        seed: 1969,
        mode: RunMode::Interactive,
    };
    let outcome = run_session(&cfg, &mut reader, &mut output).expect("storm survives cleanly");
    assert!(matches!(outcome, SessionOutcome::Quit(_)));
}

#[test]
fn binary_handles_hostile_flags_and_piped_garbage_cleanly() {
    let bin = env!("CARGO_BIN_EXE_play-lunar-lander");

    let bad_cli = Command::new(bin)
        .args(["--seed", "-99"])
        .output()
        .expect("run bad cli");
    assert!(!bad_cli.status.success());

    let mut child = Command::new(bin)
        .args(["--scripted"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn scripted");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        stdin
            .write_all(b"9223372036854775807 10\n")
            .expect("write hostile line");
    }
    let res = child.wait_with_output().expect("wait");
    assert!(!res.status.success());
}
