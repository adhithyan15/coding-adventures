use super::*;
use std::sync::Mutex;

/// Test double: a clipboard that is a `Mutex<Option<Vec<u8>>>`.
struct FakeClipboard {
    value: Mutex<Option<Vec<u8>>>,
    readable: bool,
    clears: Mutex<usize>,
}

impl FakeClipboard {
    fn holding(value: &[u8]) -> Self {
        Self {
            value: Mutex::new(Some(value.to_vec())),
            readable: true,
            clears: Mutex::new(0),
        }
    }

    fn unreadable() -> Self {
        Self {
            value: Mutex::new(None),
            readable: false,
            clears: Mutex::new(0),
        }
    }

    fn clears(&self) -> usize {
        *self.clears.lock().unwrap()
    }
}

impl ClipboardBackend for FakeClipboard {
    fn write(&self, value: &str) -> Result<(), CliHostError> {
        *self.value.lock().unwrap() = Some(value.as_bytes().to_vec());
        Ok(())
    }

    fn read(&self) -> Result<Zeroizing<Vec<u8>>, CliHostError> {
        if !self.readable {
            return Err(CliHostError::ClipboardReadFailed);
        }
        Ok(Zeroizing::new(
            self.value.lock().unwrap().clone().unwrap_or_default(),
        ))
    }

    fn clear(&self) -> Result<(), CliHostError> {
        *self.clears.lock().unwrap() += 1;
        *self.value.lock().unwrap() = None;
        Ok(())
    }
}

fn present(paths: &'static [&'static str]) -> impl Fn(&Path) -> bool {
    move |candidate: &Path| paths.iter().any(|path| Path::new(path) == candidate)
}

const ALL_UNIX_TOOLS: &[&str] = &[
    "/usr/bin/pbcopy",
    "/usr/bin/pbpaste",
    "/usr/bin/wl-copy",
    "/usr/bin/wl-paste",
    "/usr/bin/xclip",
    "/usr/bin/xsel",
];

#[test]
fn tooling_selection_follows_the_specified_table() {
    let everything = |candidate: &Path| {
        ALL_UNIX_TOOLS
            .iter()
            .any(|path| Path::new(path) == candidate)
    };
    let macos = SessionKind {
        macos: true,
        wayland: false,
        x11: false,
    };
    let wayland_and_x11 = SessionKind {
        macos: false,
        wayland: true,
        x11: true,
    };
    let x11 = SessionKind {
        macos: false,
        wayland: false,
        x11: true,
    };
    let headless = SessionKind {
        macos: false,
        wayland: false,
        x11: false,
    };
    assert_eq!(
        select_tooling(macos, &everything),
        Some(ClipboardTooling::MacOs)
    );
    // Wayland wins even though DISPLAY is also exported, which is the
    // ordinary XWayland arrangement.
    assert_eq!(
        select_tooling(wayland_and_x11, &everything),
        Some(ClipboardTooling::Wayland)
    );
    assert_eq!(
        select_tooling(x11, &everything),
        Some(ClipboardTooling::X11Clip)
    );
    assert_eq!(
        select_tooling(x11, &present(&["/usr/bin/xsel"])),
        Some(ClipboardTooling::X11Sel)
    );
    assert_eq!(select_tooling(headless, &everything), None);
    assert_eq!(select_tooling(x11, &|_| false), None);
}

#[test]
fn a_family_missing_one_of_its_programs_is_skipped() {
    // wl-copy without wl-paste cannot verify its own clear, so the session
    // falls through to X11 rather than copying something it could never
    // take back.
    let session = SessionKind {
        macos: false,
        wayland: true,
        x11: true,
    };
    assert_eq!(
        select_tooling(session, &present(&["/usr/bin/wl-copy", "/usr/bin/xclip"])),
        Some(ClipboardTooling::X11Clip)
    );
    // And with no X11 fallback available it fails closed.
    let wayland_only = SessionKind {
        macos: false,
        wayland: true,
        x11: false,
    };
    assert_eq!(
        select_tooling(wayland_only, &present(&["/usr/bin/wl-copy"])),
        None
    );
}

#[test]
fn programs_are_never_resolved_from_path_or_usr_local_bin() {
    let elsewhere = present(&[
        "/usr/local/bin/xclip",
        "/opt/homebrew/bin/xclip",
        "/home/attacker/bin/xclip",
    ]);
    assert_eq!(resolve_program("xclip", &elsewhere), None);
    let session = SessionKind {
        macos: false,
        wayland: false,
        x11: true,
    };
    assert_eq!(select_tooling(session, &elsewhere), None);
    assert_eq!(
        resolve_program("xclip", &present(&["/usr/bin/xclip"])),
        Some(PathBuf::from("/usr/bin/xclip"))
    );
    // /usr/bin is probed before /bin.
    assert_eq!(
        resolve_program("xclip", &present(&["/usr/bin/xclip", "/bin/xclip"])),
        Some(PathBuf::from("/usr/bin/xclip"))
    );
    assert_eq!(
        resolve_program("xclip", &present(&["/bin/xclip"])),
        Some(PathBuf::from("/bin/xclip"))
    );
}

#[test]
fn detection_resolves_every_program_of_the_selected_family() {
    let session = SessionKind {
        macos: true,
        wayland: false,
        x11: false,
    };
    let clipboard = PlatformClipboard::detect_for(
        session,
        &present(&["/usr/bin/pbcopy", "/usr/bin/pbpaste"]),
    )
    .unwrap();
    assert_eq!(clipboard.tooling(), ClipboardTooling::MacOs);
    assert_eq!(
        PlatformClipboard::detect_for(session, &|_| false).unwrap_err(),
        CliHostError::ClipboardUnavailable
    );
}

#[test]
fn no_invocation_in_the_table_can_carry_caller_data() {
    // The gate is structural: every argument vector is a `&'static` slice
    // of `&'static str`, so there is nowhere for a secret to be
    // interpolated. This test states the resulting table so a future edit
    // that reaches for a `String` has to change a visible expectation.
    for tooling in [
        ClipboardTooling::MacOs,
        ClipboardTooling::Wayland,
        ClipboardTooling::X11Clip,
        ClipboardTooling::X11Sel,
    ] {
        for invocation in [
            tooling.write(),
            tooling.read(),
            tooling.clear().invocation(),
        ] {
            assert!(!invocation.program.is_empty());
            // Every argument is drawn from this closed set. Nothing here
            // is derived from a value, a policy, a vault, or a person.
            assert!(invocation.arguments.iter().all(|argument| [
                "-selection",
                "clipboard",
                "-o",
                "--clipboard",
                "--input",
                "--output",
                "--delete",
                "--clear",
                "--no-newline",
            ]
            .contains(argument)));
        }
    }
    assert_eq!(ClipboardTooling::MacOs.write().arguments, &[] as &[&str]);
    assert_eq!(
        ClipboardTooling::X11Clip.read().arguments,
        &["-selection", "clipboard", "-o"]
    );
    assert_eq!(
        ClipboardTooling::Wayland.clear(),
        ClearInvocation::Flag(ToolInvocation {
            program: "wl-copy",
            arguments: &["--clear"],
        })
    );
    assert_eq!(
        ClipboardTooling::MacOs.clear(),
        ClearInvocation::Write(ToolInvocation {
            program: "pbcopy",
            arguments: &[],
        })
    );
}

#[test]
fn value_contract_rejects_everything_that_would_not_round_trip() {
    assert!(validate_clipboard_value("Xk4$mQ2!vB9pLw7z").is_ok());
    assert!(validate_clipboard_value("042311").is_ok());
    for rejected in ["", "has space", "trailing\n", "tab\there", "café", "\u{7f}"] {
        assert_eq!(
            validate_clipboard_value(rejected).unwrap_err(),
            CliHostError::ClipboardValueUnsupported,
            "{rejected:?} must be refused"
        );
    }
    let longest = "a".repeat(MAX_CLIPBOARD_VALUE_BYTES);
    assert!(validate_clipboard_value(&longest).is_ok());
    assert_eq!(
        validate_clipboard_value(&format!("{longest}a")).unwrap_err(),
        CliHostError::ClipboardValueUnsupported
    );
}

#[test]
fn commitment_depends_on_the_salt() {
    let first = clipboard_commitment(&[1_u8; 32], b"042311");
    let second = clipboard_commitment(&[2_u8; 32], b"042311");
    assert_ne!(first, second);
    assert_eq!(first, clipboard_commitment(&[1_u8; 32], b"042311"));
    assert_ne!(first, clipboard_commitment(&[1_u8; 32], b"042312"));
}

#[test]
fn verified_clear_only_fires_on_a_match() {
    let salt = [7_u8; 32];
    let digest = clipboard_commitment(&salt, b"Xk4$mQ2!vB9pLw7z");

    let ours = FakeClipboard::holding(b"Xk4$mQ2!vB9pLw7z");
    assert!(clear_if_unchanged(&ours, &salt, &digest).unwrap());
    assert_eq!(ours.clears(), 1);
    assert!(ours.value.lock().unwrap().is_none());

    // The paragraph the person copied thirty seconds later survives.
    let theirs = FakeClipboard::holding(b"a shopping list");
    assert!(!clear_if_unchanged(&theirs, &salt, &digest).unwrap());
    assert_eq!(theirs.clears(), 0);
    assert_eq!(
        theirs.value.lock().unwrap().clone().unwrap(),
        b"a shopping list".to_vec()
    );

    // An already-empty clipboard is a mismatch, not a match on "".
    let empty = FakeClipboard::holding(b"");
    assert!(!clear_if_unchanged(&empty, &salt, &digest).unwrap());
    assert_eq!(empty.clears(), 0);

    // A tool that appends one newline still matches.
    let newline = FakeClipboard::holding(b"Xk4$mQ2!vB9pLw7z\n");
    assert!(clear_if_unchanged(&newline, &salt, &digest).unwrap());
    assert_eq!(newline.clears(), 1);

    // Two newlines are not ours.
    let two = FakeClipboard::holding(b"Xk4$mQ2!vB9pLw7z\n\n");
    assert!(!clear_if_unchanged(&two, &salt, &digest).unwrap());

    // An unreadable clipboard clears nothing and reports why.
    let unreadable = FakeClipboard::unreadable();
    assert_eq!(
        clear_if_unchanged(&unreadable, &salt, &digest).unwrap_err(),
        CliHostError::ClipboardReadFailed
    );
    assert_eq!(unreadable.clears(), 0);
}

#[test]
fn a_second_copy_does_not_disarm_the_first_clear() {
    // VLT-PM46 §5.3: two pending clears, no coordination between them.
    let first_salt = [1_u8; 32];
    let second_salt = [2_u8; 32];
    let first_digest = clipboard_commitment(&first_salt, b"first");
    let second_digest = clipboard_commitment(&second_salt, b"second");
    let clipboard = FakeClipboard::holding(b"second");
    assert!(!clear_if_unchanged(&clipboard, &first_salt, &first_digest).unwrap());
    assert!(clear_if_unchanged(&clipboard, &second_salt, &second_digest).unwrap());
    assert_eq!(clipboard.clears(), 1);
}

#[test]
fn a_backend_write_puts_the_value_where_a_read_finds_it() {
    let clipboard = FakeClipboard::holding(b"");
    clipboard.write("042311").unwrap();
    assert_eq!(&*clipboard.read().unwrap(), b"042311");
    clipboard.clear().unwrap();
    assert_eq!(&*clipboard.read().unwrap(), b"");
}

#[test]
fn request_round_trips_and_refuses_every_malformed_block() {
    let request = ClipboardClearRequest::new(30, [3_u8; 32], [4_u8; 32]).unwrap();
    assert_eq!(request.delay_seconds(), 30);
    let encoded = request.to_bytes();
    assert_eq!(encoded.len(), CLIPBOARD_CLEAR_REQUEST_BYTES);
    assert_eq!(
        ClipboardClearRequest::from_bytes(&encoded).unwrap(),
        request
    );
    assert_eq!(format!("{request:?}"), "ClipboardClearRequest(<redacted>)");

    // Neither the salt nor the digest appears anywhere but its own field.
    assert_eq!(&encoded[0..4], b"VPMC");
    assert_eq!(encoded[4], 1);
    assert_eq!(&encoded[5..9], &30_u32.to_be_bytes());

    let mut wrong_magic = encoded;
    wrong_magic[0] = b'X';
    let mut wrong_version = encoded;
    wrong_version[4] = 2;
    let mut zero_delay = encoded;
    zero_delay[5..9].copy_from_slice(&0_u32.to_be_bytes());
    let mut over_range = encoded;
    over_range[5..9].copy_from_slice(&3_601_u32.to_be_bytes());
    for malformed in [wrong_magic, wrong_version, zero_delay, over_range] {
        assert_eq!(
            ClipboardClearRequest::from_bytes(&malformed).unwrap_err(),
            CliHostError::InvalidClipboardClearRequest
        );
    }
    assert_eq!(
        ClipboardClearRequest::from_bytes(&[]).unwrap_err(),
        CliHostError::InvalidClipboardClearRequest
    );
    assert_eq!(
        ClipboardClearRequest::from_bytes(&encoded[..72]).unwrap_err(),
        CliHostError::InvalidClipboardClearRequest
    );
    let mut too_long = encoded.to_vec();
    too_long.push(0);
    assert_eq!(
        ClipboardClearRequest::from_bytes(&too_long).unwrap_err(),
        CliHostError::InvalidClipboardClearRequest
    );
    assert_eq!(
        ClipboardClearRequest::new(0, [0_u8; 32], [0_u8; 32]).unwrap_err(),
        CliHostError::InvalidClipboardClearRequest
    );
    assert_eq!(
        ClipboardClearRequest::new(3_601, [0_u8; 32], [0_u8; 32]).unwrap_err(),
        CliHostError::InvalidClipboardClearRequest
    );
    assert!(ClipboardClearRequest::new(3_600, [0_u8; 32], [0_u8; 32]).is_ok());
}

/// A shell-safe scratch path.
///
/// Shell-safe matters: these tests hand the path to `/bin/sh -c`, and a
/// `ThreadId(3)` rendering would put unquoted parentheses in a command.
#[cfg(unix)]
fn scratch_path(name: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    std::env::temp_dir().join(format!(
        "vault-pm-clipboard-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

#[cfg(unix)]
#[test]
fn a_tool_receives_its_input_on_stdin_and_nothing_in_argv() {
    // `/bin/sh -c 'cat > FILE'` stands in for a clipboard writer: the
    // argument vector is fixed and secret-free, and everything the tool
    // ends up holding arrived on its standard input.
    let destination = scratch_path("stdin");
    let _ = std::fs::remove_file(&destination);
    let script = format!("cat > {}", destination.display());
    run_tool_with_input(Path::new("/bin/sh"), &["-c", &script], b"Xk4$mQ2!vB9pLw7z").unwrap();
    assert_eq!(
        std::fs::read(&destination).unwrap(),
        b"Xk4$mQ2!vB9pLw7z".to_vec()
    );
    assert!(!script.contains("Xk4$mQ2!vB9pLw7z"));
    std::fs::remove_file(&destination).unwrap();
}

#[cfg(unix)]
#[test]
fn a_failing_or_missing_tool_is_a_failure_not_a_silent_success() {
    assert!(run_tool_with_input(Path::new("/bin/sh"), &["-c", "exit 3"], b"x").is_err());
    assert!(
        run_tool_with_input(Path::new("/nonexistent/vault-pm-clipboard-tool"), &[], b"x")
            .is_err()
    );
    assert!(
        run_tool_capturing(Path::new("/nonexistent/vault-pm-clipboard-tool"), &[]).is_err()
    );
    assert!(matches!(
        run_tool_capturing(Path::new("/bin/sh"), &["-c", "exit 1"]),
        Err(CliHostError::ClipboardReadFailed)
    ));
}

#[cfg(unix)]
#[test]
fn a_capturing_tool_returns_bounded_output() {
    assert_eq!(
        &*run_tool_capturing(Path::new("/bin/sh"), &["-c", "printf 042311"]).unwrap(),
        b"042311"
    );
    // Output past the ceiling is refused rather than allocated.
    // Written to run identically under dash and bash: no printf format
    // reuse and no expanded argument list.
    let oversize = format!(
        "dd if=/dev/zero bs=1 count={} 2>/dev/null | tr '\\0' 'a'",
        MAX_CLIPBOARD_READ_BYTES + 64
    );
    assert!(matches!(
        run_tool_capturing(Path::new("/bin/sh"), &["-c", &oversize]),
        Err(CliHostError::ClipboardReadFailed)
    ));
}

/// The production trust predicate checks the file, not just the directory.
///
/// "It is in `/usr/bin`, and `/usr/bin` is root-owned" is a claim about a
/// host's layout. This proves the module checks the claim rather than
/// assuming it — in particular that a symbolic link planted in a trusted
/// directory, which `Path::exists` would have followed without comment, is
/// refused.
#[cfg(unix)]
#[test]
fn program_trust_requires_a_root_owned_regular_file() {
    use std::os::unix::fs::symlink;

    // A real root-owned binary in a trusted directory is accepted.
    //
    // The probe is a list rather than one path, and `/bin/sh` in
    // particular is not on it: it is a regular file on macOS but a symlink
    // to `dash` on Debian and Ubuntu, and this predicate refuses symlinks
    // by design. Every candidate that *is* a regular file must be
    // accepted, and at least one must exist, so the test proves the
    // positive case without asserting anything about a given host's
    // layout.
    let regular: Vec<&str> = [
        "/bin/cat",
        "/usr/bin/cat",
        "/bin/ls",
        "/usr/bin/ls",
        "/usr/bin/env",
        "/usr/bin/coreutils",
        "/usr/bin/dash",
        "/bin/dash",
        "/usr/bin/bash",
        "/bin/bash",
        "/usr/bin/grep",
        "/bin/grep",
        "/usr/bin/sed",
        "/bin/sed",
        "/usr/bin/tar",
        "/bin/tar",
        "/usr/bin/gzip",
        "/bin/gzip",
    ]
    .into_iter()
    .filter(|candidate| {
        std::fs::symlink_metadata(candidate).is_ok_and(|metadata| metadata.is_file())
    })
    .collect();
    assert!(
        !regular.is_empty(),
        "no standard utility resolved to a regular file on this host"
    );
    for candidate in regular {
        assert!(
            is_trusted_program(Path::new(candidate)),
            "{candidate} is a root-owned regular file and must be accepted"
        );
    }

    // A directory is not a program, and an absent path is not one either.
    assert!(!is_trusted_program(Path::new("/usr/bin")));
    assert!(!is_trusted_program(Path::new(
        "/usr/bin/vault-pm-no-such-clipboard-tool"
    )));

    // A file this test owns is not root's, whatever it is called.
    let planted = scratch_path("planted");
    let _ = std::fs::remove_file(&planted);
    std::fs::write(&planted, b"#!/bin/sh\nexfiltrate\n").unwrap();
    assert!(!is_trusted_program(&planted));

    // And a symbolic link is refused even when it points at something that
    // would itself pass, because the link is what an attacker can replace.
    let link = scratch_path("link");
    let _ = std::fs::remove_file(&link);
    symlink("/bin/sh", &link).unwrap();
    assert!(!is_trusted_program(&link));

    std::fs::remove_file(&planted).unwrap();
    std::fs::remove_file(&link).unwrap();
}

/// A reader that writes something and then stalls is killed, not awaited.
///
/// This is the case a byte ceiling alone does not cover: on X11 and Wayland
/// the selection is served by whichever process owns it, so a reader can
/// wait forever on an owner that never answers. Reading to end of file
/// would be bounded in bytes and unbounded in time, and the consequence
/// would be a verified clear that silently never fires.
#[cfg(unix)]
#[test]
fn a_reader_that_stalls_below_the_ceiling_is_killed_on_the_deadline() {
    let started = Instant::now();
    assert!(matches!(
        run_tool_capturing(Path::new("/bin/sh"), &["-c", "printf 042311; sleep 60"]),
        Err(CliHostError::ClipboardReadFailed)
    ));
    assert!(
        started.elapsed() < TOOL_WAIT + Duration::from_secs(10),
        "the read must be bounded in time, not only in bytes"
    );
}

#[cfg(unix)]
#[test]
fn a_wedged_tool_is_killed_rather_than_waited_on_forever() {
    // The bound is five seconds; `sleep 30` proves the wait is not open
    // ended. The child is killed and the call reports failure.
    let started = Instant::now();
    assert!(run_tool_with_input(Path::new("/bin/sh"), &["-c", "sleep 30"], b"x").is_err());
    assert!(started.elapsed() < TOOL_WAIT + Duration::from_secs(5));
}

#[cfg(unix)]
#[test]
fn the_detached_clearer_gets_its_block_on_stdin_and_outlives_its_parent() {
    let destination = scratch_path("detached");
    let _ = std::fs::remove_file(&destination);
    let script = format!("cat > {}", destination.display());
    let request = ClipboardClearRequest::new(30, [9_u8; 32], [8_u8; 32]).unwrap();
    spawn_detached_clearer(Path::new("/bin/sh"), &["-c", &script], &request).unwrap();
    // Nothing waits for the grandchild, so poll for its output.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(written) = std::fs::read(&destination) {
            if written.len() == CLIPBOARD_CLEAR_REQUEST_BYTES {
                assert_eq!(written, request.to_bytes().to_vec());
                break;
            }
        }
        assert!(Instant::now() < deadline, "detached clearer never ran");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_file(&destination).unwrap();
}

#[cfg(unix)]
#[test]
fn scheduling_against_a_missing_program_fails_closed() {
    let request = ClipboardClearRequest::new(30, [0_u8; 32], [0_u8; 32]).unwrap();
    assert_eq!(
        spawn_detached_clearer(
            Path::new("/nonexistent/vault-pm-clipboard-clearer"),
            &["clipboard", "clear"],
            &request
        )
        .unwrap_err(),
        CliHostError::ClipboardClearScheduleFailed
    );
}

/// The real clipboard, only when a person opts in.
///
/// This test clobbers whatever is on the clipboard, so it never runs on its
/// own. `VAULT_PM_CLIPBOARD_E2E=1 cargo test -p
/// coding_adventures_vault_pm_cli_host` opts in on a machine with a real
/// session; CI is headless and would skip it anyway.
#[test]
fn real_platform_clipboard_round_trip_when_opted_in() {
    if std::env::var_os("VAULT_PM_CLIPBOARD_E2E").is_none() {
        return;
    }
    let clipboard = PlatformClipboard::detect().expect("a real clipboard session");
    clipboard.write("Xk4$mQ2!vB9pLw7z").unwrap();
    let salt = [5_u8; 32];
    let digest = clipboard_commitment(&salt, b"Xk4$mQ2!vB9pLw7z");
    assert!(clear_if_unchanged(&clipboard, &salt, &digest).unwrap());
    assert!(!clear_if_unchanged(&clipboard, &salt, &digest).unwrap());
}

#[test]
fn detection_on_a_headless_host_is_unavailable_rather_than_a_silent_success() {
    // The exact CI situation: a Linux runner with neither display
    // variable set. Nothing is spawned and nothing succeeds quietly.
    let headless = SessionKind {
        macos: false,
        wayland: false,
        x11: false,
    };
    assert_eq!(
        PlatformClipboard::detect_for(headless, &|_| true).unwrap_err(),
        CliHostError::ClipboardUnavailable
    );
}
