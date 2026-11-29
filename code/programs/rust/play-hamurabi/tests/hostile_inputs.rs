//! Hostile-input CLI, parser, and game-loop tests for `play-hamurabi`.

#![forbid(unsafe_code)]

use std::io::{Cursor, Write};
use std::process::{Command, Stdio};

use play_hamurabi::{
    parse_cli_args, parse_first_prompt_line, parse_signed_i32_token, parse_unsigned_u32_token,
    read_line_bounded, run_session, CliConfig, CliError, InputError, PlayError, RunMode,
    SessionOutcome, MAX_INPUT_LINE_BYTES,
};

#[test]
fn hostile_cli_arguments_rejected_without_panic() {
    assert_eq!(parse_cli_args(["--seed"]), Err(CliError::MissingSeedValue));
    assert!(matches!(
        parse_cli_args(["--seed", "-1"]),
        Err(CliError::InvalidSeed(_))
    ));
    assert!(matches!(
        parse_cli_args(["--seed", "99999999999999999999999999"]),
        Err(CliError::InvalidSeed(_))
    ));
    assert!(matches!(
        parse_cli_args(["--seed=+10"]),
        Err(CliError::InvalidSeed(_))
    ));
    assert_eq!(
        parse_cli_args(["--demo", "--scripted"]),
        Err(CliError::ConflictingModes)
    );
    assert_eq!(
        parse_cli_args(["--unknown-flag"]),
        Err(CliError::UnknownFlag("--unknown-flag".to_string()))
    );
    assert_eq!(
        parse_cli_args(["positional"]),
        Err(CliError::UnexpectedArgument("positional".to_string()))
    );

    let huge_flag = format!("--{}", "x".repeat(65_536));
    assert!(matches!(
        parse_cli_args([huge_flag.as_str()]),
        Err(CliError::UnknownFlag(_))
    ));
}

#[test]
fn hostile_integer_tokens_and_extremes_never_panic() {
    let signed_hostile = [
        ("", InputError::EmptyInput),
        ("   \t ", InputError::EmptyInput),
        ("abc", InputError::InvalidInteger),
        ("12.34", InputError::InvalidInteger),
        ("1_000", InputError::InvalidInteger),
        ("12\x0034", InputError::InvalidInteger),
        (&i64::MAX.to_string(), InputError::OutOfRange),
        (&i64::MIN.to_string(), InputError::OutOfRange),
        (&u64::MAX.to_string(), InputError::OutOfRange),
        ("2147483648", InputError::OutOfRange),
        ("-2147483649", InputError::OutOfRange),
        (
            "99999999999999999999999999999999999",
            InputError::OutOfRange,
        ),
    ];

    for (raw, expected) in signed_hostile {
        assert_eq!(parse_signed_i32_token(raw), Err(expected), "input: {raw:?}");
    }

    let unsigned_hostile = [
        ("", InputError::EmptyInput),
        ("-1", InputError::NegativeValue),
        ("-2147483648", InputError::NegativeValue),
        ("-abc", InputError::InvalidInteger),
        (&i64::MAX.to_string(), InputError::OutOfRange),
        (&i64::MIN.to_string(), InputError::NegativeValue),
        ("4294967296", InputError::OutOfRange),
        ("nan", InputError::InvalidInteger),
        ("inf", InputError::InvalidInteger),
    ];

    for (raw, expected) in unsigned_hostile {
        assert_eq!(
            parse_unsigned_u32_token(raw),
            Err(expected),
            "input: {raw:?}"
        );
    }

    // Two tokens or four tokens on first prompt line must fail cleanly.
    assert_eq!(
        parse_first_prompt_line("10 20"),
        Err(InputError::InvalidTokenCount)
    );
    assert_eq!(
        parse_first_prompt_line("10 20 30 40"),
        Err(InputError::InvalidTokenCount)
    );
    assert_eq!(
        parse_first_prompt_line("0 9223372036854775807 0"),
        Err(InputError::OutOfRange)
    );
}

#[test]
fn huge_lines_and_invalid_utf8_bounded_without_oom_or_panic() {
    let mut payload = vec![b'9'; MAX_INPUT_LINE_BYTES + 100_000];
    payload.push(b'\n');
    payload.extend_from_slice(b"quit\n");

    let mut reader = Cursor::new(payload);
    let first = read_line_bounded(&mut reader, MAX_INPUT_LINE_BYTES);
    assert_eq!(first, Err(InputError::LineTooLong));

    // Following line after the drained oversized line is still intact!
    let second = read_line_bounded(&mut reader, MAX_INPUT_LINE_BYTES);
    assert_eq!(second, Ok(Some("quit".to_string())));

    // Non-UTF-8 bytes rejected cleanly.
    let mut bad_utf8 = Cursor::new(b"\xff\xfe\x80\n".as_slice());
    assert_eq!(
        read_line_bounded(&mut bad_utf8, MAX_INPUT_LINE_BYTES),
        Err(InputError::InvalidUtf8)
    );
}

#[test]
fn eof_mid_turn_never_panics_or_loops() {
    // Interactive mode: EOF after prompt 1 (acres_delta) and after prompt 2 (feed).
    for truncated in [
        b"".as_slice(),
        b"0\n".as_slice(),
        b"0\n2000\n".as_slice(),
        b"garbage\n0\n".as_slice(),
    ] {
        let mut reader = Cursor::new(truncated);
        let mut output = Vec::new();
        let cfg = CliConfig {
            seed: 2,
            mode: RunMode::Interactive,
        };
        let outcome =
            run_session(&cfg, &mut reader, &mut output).expect("interactive EOF exits cleanly");
        assert!(matches!(outcome, SessionOutcome::Eof(_)));
    }

    // Scripted mode: EOF after prompt 1 or 2 returns UnexpectedEofMidTurn.
    for truncated in [b"0\n".as_slice(), b"0\n2000\n".as_slice()] {
        let mut reader = Cursor::new(truncated);
        let mut output = Vec::new();
        let cfg = CliConfig {
            seed: 2,
            mode: RunMode::Scripted,
        };
        let err = run_session(&cfg, &mut reader, &mut output)
            .expect_err("scripted mid-turn EOF must return error");
        assert_eq!(err, PlayError::UnexpectedEofMidTurn { year: 1 });
    }
}

#[test]
fn hostile_interactive_stream_storm_zero_panics() {
    // Mix of malformed lines, huge lines, negative numbers, i64::MAX, invalid orders, then quit.
    let mut stream = Vec::new();
    stream.extend_from_slice(b"\n   \nhello world\n9223372036854775807\n-9223372036854775808\n");
    stream.extend(std::iter::repeat_n(b'A', MAX_INPUT_LINE_BYTES * 3));
    stream.extend_from_slice(b"\n0 -5 100\n0 9223372036854775807 0\n5000 0 0\nquit\n");

    let mut reader = Cursor::new(stream);
    let mut output = Vec::new();
    let cfg = CliConfig {
        seed: 1968,
        mode: RunMode::Interactive,
    };
    let outcome = run_session(&cfg, &mut reader, &mut output).expect("storm survives cleanly");
    assert!(matches!(outcome, SessionOutcome::Quit(_)));
}

#[test]
fn binary_handles_hostile_flags_and_piped_garbage_cleanly() {
    let bin = env!("CARGO_BIN_EXE_play-hamurabi");

    let bad_cli = Command::new(bin)
        .args(["--seed", "999999999999999999999999"])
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
            .write_all(b"0 9223372036854775807 0\n")
            .expect("write hostile line");
    }
    let res = child.wait_with_output().expect("wait");
    assert!(!res.status.success());
}
