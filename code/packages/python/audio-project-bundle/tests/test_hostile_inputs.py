"""Zero-CVE hostile-input test suite for audio-project-bundle (AUD10)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_project_bundle import (
    MAX_ALLOC_BYTES,
    MAX_ASSETS,
    MAX_EDL_BYTES,
    MAX_EDL_EVENTS,
    MAX_EDL_LINE_BYTES,
    MAX_JOURNAL_BYTES,
    MAX_JOURNAL_ENTRIES,
    MAX_JSON_DEPTH,
    MAX_JSON_STRING_BYTES,
    MAX_LABEL_BYTES,
    MAX_LABEL_TEXT_BYTES,
    MAX_LABELS,
    MAX_MANIFEST_BYTES,
    MAX_PATH_BYTES,
    MAX_PATH_SEGMENTS,
    MAX_SEGMENT_BYTES,
    MAX_TRACKS,
    MAX_WORK_BUDGET,
    SCHEMA_VERSION,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    AssetCount,
    AssetKind,
    AssetRef,
    AudacityLabel,
    AutosaveJournal,
    BudgetStep,
    BundleError,
    CanonicalRelPath,
    ChainStep,
    EdlDocument,
    EdlEditType,
    EdlEvent,
    EdlFrameRate,
    JournalEntry,
    JournalOpKind,
    JournalRecovery,
    JournalStep,
    ManifestByteCount,
    PathBounds,
    ProjectManifest,
    RecoveryStopReason,
    Timecode,
    WorkBudget,
    format_audacity_labels,
    format_cmx3600_edl,
    parse_audacity_labels,
    parse_cmx3600_edl,
    parse_json_budgeted,
    resolve_work_budget,
    serialize_canonical_json_budgeted,
    validate_alloc_budget_u64,
    validate_asset_budget_u64,
    validate_edl_label_bounds_u64,
    validate_journal_step_u64,
    validate_manifest_bytes_u64,
    validate_path_bounds_u64,
    validate_project_name,
    validate_relative_path,
    validate_work_budget_u64,
    verify_asset_bytes,
    verify_chain_step_u64,
)


def test_hostile_cwe22_paths_windows_devices_bidi_and_symlinks() -> None:
    budget = WorkBudget.new()

    bad_paths = [
        "",
        ".",
        "..",
        "../secret.wav",
        "audio/../secret.wav",
        "audio/./take.wav",
        "/etc/passwd",
        "/",
        "audio/",
        "audio//take.wav",
        r"\windows\system32",
        r"\\server\share\clip.wav",
        r"..\clip.wav",
        r"audio\take.wav",
        "C:",
        "C:clip.wav",
        r"C:\audio\clip.wav",
        "C:/audio/clip.wav",
        "clip.wav:Zone.Identifier",
        "audio:stream/clip.wav",
        "clip\0.wav",
        "audio/\x01bad.wav",
        "audio/\x7fbad.wav",
        "audio/clip\n.wav",
        "audio/clip\t.wav",
        "audio/bad*name.wav",
        "audio/bad?name.wav",
        'audio/bad"name.wav',
        "audio/bad<name.wav",
        "audio/bad>name.wav",
        "audio/bad|name.wav",
        " leading.wav",
        "audio/foo. ",
        "CON .wav",
        "audio/trailing ",
        "audio/trailing.",
        "audio/con.",
        "audio/con.wav",
        "PRN",
        "aux.txt",
        "audio/NUL.wav",
        "audio/sub/nul.tar.gz",
        "CONIN$",
        "CONOUT$.txt",
        "audio/CLOCK$",
        "audio/COM\u00B9.wav",
        "audio/LPT\u00B2.txt",
        "audio/com\u00B3",
        "audio/lpt\u00B9.flac",
        "audio/take_\u202Evaw.exe",
        "audio/\uFEFFclip.wav",
        "audio/clip\u200B.wav",
        "audio/soft\u00ADhyphen.wav",
        "a" * (MAX_PATH_BYTES + 1),
        "a" * (MAX_SEGMENT_BYTES + 1),
        "/".join(["s"] * (MAX_PATH_SEGMENTS + 1)),
    ]
    for n in range(1, 10):
        bad_paths.append(f"COM{n}")
        bad_paths.append(f"audio/com{n}.wav")
        bad_paths.append(f"LPT{n}")
        bad_paths.append(f"audio/lpt{n}.flac")

    for p in bad_paths:
        with raises(BundleError):
            validate_relative_path(p, budget)

    for ok in (
        "audio/console.wav",
        "audio/v1.2.take_01-final.wav",
        "audio/aux_bus.wav",
        "takes/my clip 01.wav",
    ):
        assert validate_relative_path(ok, budget).as_str() == ok

    asset = AssetRef.from_bytes(
        "c1", AssetKind.AUDIO_PCM, "audio/c1.wav", b"pcm", budget
    )
    hex_digest = asset.to_json_value()["content_sha256"]
    bind_hex = asset.to_json_value()["binding_sha256"]

    for bad_kind in (
        "symlink",
        "junction",
        "hardlink",
        "reparse",
        "device",
        "fifo",
        "socket",
    ):
        raw = (
            f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P",'
            f'"sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,'
            f'"assets":[{{"asset_id":"c1","kind":"{bad_kind}",'
            f'"rel_path":"audio/c1.wav","byte_len":3,'
            f'"content_sha256":"{hex_digest}","binding_sha256":"{bind_hex}"}}]}}'
        ).encode()
        with raises(BundleError) as exc:
            ProjectManifest.from_json_bytes(raw, budget)
        assert exc.value.kind == "PathViolation"

    for extra_marker in ('"is_symlink":true', '"is_symlink":false'):
        raw_m = (
            f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P",'
            f'"sample_rate_hz":48000,"frame_rate":"30",{extra_marker},'
            f'"tracks_count":1,"assets":[]}}'
        ).encode()
        with raises(BundleError) as exc:
            ProjectManifest.from_json_bytes(raw_m, budget)
        assert exc.value.kind == "PathViolation"

    raw_target = (
        f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P",'
        f'"sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,'
        f'"assets":[{{"asset_id":"c1","kind":"audio_pcm",'
        f'"rel_path":"audio/c1.wav","byte_len":3,'
        f'"content_sha256":"{hex_digest}","binding_sha256":"{bind_hex}",'
        f'"symlink_target":"/etc/passwd"}}]}}'
    ).encode()
    with raises(BundleError) as exc:
        ProjectManifest.from_json_bytes(raw_target, budget)
    assert exc.value.kind == "PathViolation"


def test_hostile_json_bounds_duplicate_keys_trailing_and_non_finite() -> None:
    budget = WorkBudget.new()

    huge = b" " * (MAX_MANIFEST_BYTES + 1)
    with raises(BundleError) as exc:
        parse_json_budgeted(huge, budget)
    assert exc.value.limit == "MAX_MANIFEST_BYTES"

    too_deep = (
        "[" * (MAX_JSON_DEPTH + 1) + "0" + "]" * (MAX_JSON_DEPTH + 1)
    ).encode("ascii")
    with raises(BundleError) as exc:
        parse_json_budgeted(too_deep, budget)
    assert exc.value.limit == "MAX_JSON_DEPTH"

    exact_deep = ("[" * MAX_JSON_DEPTH + "0" + "]" * MAX_JSON_DEPTH).encode(
        "ascii"
    )
    parsed_deep = parse_json_budgeted(exact_deep, budget)
    assert serialize_canonical_json_budgeted(parsed_deep, budget) == exact_deep

    nested: object = 1
    for _ in range(MAX_JSON_DEPTH + 1):
        nested = [nested]
    with raises(BundleError) as exc:
        serialize_canonical_json_budgeted(nested, budget)
    assert exc.value.limit == "MAX_JSON_DEPTH"

    with raises(BundleError) as exc:
        parse_json_budgeted(br'{"a":1,"a":2}', budget)
    assert exc.value.kind == "DuplicateKey"

    with raises(BundleError) as exc:
        parse_json_budgeted(br'{"outer":{"k":1,"k":2}}', budget)
    assert exc.value.kind == "DuplicateKey"

    for trailing in (br'{"a":1} trailing', b"[1,2] 3"):
        with raises(BundleError) as exc:
            parse_json_budgeted(trailing, budget)
        assert exc.value.kind == "MalformedJson"

    for bad_json in (
        b"",
        b"   ",
        b"NaN",
        b"Infinity",
        b"-Infinity",
        b"[1, NaN]",
        b"1e500",
        b"01",
        b"+1",
        b".5",
        b"1.",
        b"1e",
        b"[1,]",
        br'{"a":1,}',
        br'"\uD800"',
        br'"\uDC00"',
        br'"\uD800\u0041"',
        b'"raw\nnewline"',
        b'"\xff"',
    ):
        with raises(BundleError):
            parse_json_budgeted(bad_json, budget)

    for non_fin in (math.nan, math.inf, -math.inf):
        with raises(BundleError):
            serialize_canonical_json_budgeted(non_fin, budget)

    for bad_obj in (b"bytes", {1: "non-str-key"}, object()):
        with raises(BundleError):
            serialize_canonical_json_budgeted(bad_obj, budget)

    huge_str = f'"{"x" * (MAX_JSON_STRING_BYTES + 1)}"'.encode("ascii")
    with raises(BundleError) as exc:
        parse_json_budgeted(huge_str, budget)
    assert exc.value.limit == "MAX_JSON_STRING_BYTES"


def test_hostile_manifest_assets_binding_and_types() -> None:
    budget = WorkBudget.new()

    with raises(BundleError) as exc:
        validate_asset_budget_u64(MAX_ASSETS, 1)
    assert exc.value.limit == "MAX_ASSETS"

    manifest = ProjectManifest.new("Big", 48_000, EdlFrameRate.FPS_30, 1)
    for i in range(MAX_ASSETS):
        manifest.assets.append(
            AssetRef.create(
                f"a{i:05d}",
                AssetKind.METADATA,
                f"meta/f{i:05d}.bin",
                0,
                b"\x00" * 32,
                budget,
            )
        )
    extra = AssetRef.create(
        "extra", AssetKind.METADATA, "meta/extra.bin", 0, b"\x00" * 32, budget
    )
    with raises(BundleError) as exc:
        manifest.add_asset(extra, budget)
    assert exc.value.limit == "MAX_ASSETS"

    real_asset = AssetRef.from_bytes(
        "real", AssetKind.AUDIO_PCM, "audio/real.wav", b"hello", budget
    )
    with raises(BundleError) as exc:
        verify_asset_bytes(real_asset, b"hellx", budget)
    assert exc.value.kind == "ChecksumMismatch"
    with raises(BundleError) as exc:
        verify_asset_bytes(real_asset, b"hello!", budget)
    assert exc.value.kind == "ChecksumMismatch"

    # Mutated AssetRef rejected in add_asset and to_canonical_json_bytes.
    m2 = ProjectManifest.new("Mut", 48_000, EdlFrameRate.FPS_24, 1)
    object.__setattr__(real_asset, "byte_len", 999_999)
    with raises(BundleError) as exc:
        m2.add_asset(real_asset, budget)
    assert exc.value.kind == "ChecksumMismatch"
    m2.assets.append(real_asset)
    with raises(BundleError) as exc:
        m2.to_canonical_json_bytes(budget)
    assert exc.value.kind == "ChecksumMismatch"

    # Fail-closed manifest JSON type confusion & missing binding_sha256.
    a_ok = AssetRef.from_bytes(
        "c1", AssetKind.AUDIO_PCM, "audio/c1.wav", b"pcm", budget
    )
    m_ok = ProjectManifest.new("Orig", 48_000, EdlFrameRate.FPS_24, 2)
    m_ok.add_asset(a_ok, budget)
    valid_json = m_ok.to_canonical_json_bytes(budget).decode("utf-8")

    bad_fr = valid_json.replace('"frame_rate":"24"', '"frame_rate":[1,2,3]')
    with raises(BundleError) as exc:
        ProjectManifest.from_json_bytes(bad_fr.encode("utf-8"), budget)
    assert exc.value.field == "frame_rate"

    bool_sr = valid_json.replace(
        '"sample_rate_hz":48000', '"sample_rate_hz":true'
    )
    with raises(BundleError):
        ProjectManifest.from_json_bytes(bool_sr.encode("utf-8"), budget)

    bool_tc = valid_json.replace('"tracks_count":2', '"tracks_count":false')
    with raises(BundleError):
        ProjectManifest.from_json_bytes(bool_tc.encode("utf-8"), budget)

    content_hex = a_ok.to_json_value()["content_sha256"]
    no_bind = (
        f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P",'
        f'"sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,'
        f'"assets":[{{"asset_id":"c1","kind":"audio_pcm",'
        f'"rel_path":"audio/c1.wav","byte_len":3,'
        f'"content_sha256":"{content_hex}"}}]}}'
    ).encode()
    with raises(BundleError) as exc:
        ProjectManifest.from_json_bytes(no_bind, budget)
    assert exc.value.field == "binding_sha256"


def test_hostile_journal_corruption_truncation_sequence_and_limits() -> None:
    budget = WorkBudget.new()
    journal = AutosaveJournal.new()
    for i in range(5):
        journal.append(
            JournalOpKind.ADD_LABEL,
            f"{i}.0\t{i}.5\tMark {i}\n".encode(),
            budget,
        )
    encoded = bytearray(journal.encode_bytes(budget))

    # Flip 1 byte in payload of entry 4.
    tampered = bytearray(encoded)
    tampered[-3] ^= 0x01
    with raises(BundleError) as exc:
        AutosaveJournal.verify_bytes_strict(tampered, budget)
    assert exc.value.kind == "ChecksumMismatch"
    assert exc.value.seq == 4

    rec = AutosaveJournal.recover_from_bytes(tampered, budget)
    assert len(rec.entries) == 4
    assert rec.stop_reason == RecoveryStopReason.corrupt_entry_at(4)

    # Corrupt magic / version / too short.
    bad_magic = bytearray(encoded)
    bad_magic[0] = ord("X")
    with raises(BundleError):
        AutosaveJournal.recover_from_bytes(bad_magic, budget)
    with raises(BundleError):
        AutosaveJournal.recover_from_bytes(b"AJR1", budget)
    bad_ver = bytearray(encoded)
    bad_ver[4] = 99
    with raises(BundleError):
        AutosaveJournal.recover_from_bytes(bad_ver, budget)

    # Sequence gap in entry 1.
    bad_seq = bytearray(encoded)
    e0_len = 81 + len(journal.entries()[0].payload)
    bad_seq[6 + e0_len] ^= 0x01
    with raises(BundleError) as exc:
        AutosaveJournal.verify_bytes_strict(bad_seq, budget)
    assert exc.value.kind == "SequenceError"
    assert exc.value.expected == 1
    assert exc.value.actual == 0

    rec_seq = AutosaveJournal.recover_from_bytes(bad_seq, budget)
    assert len(rec_seq.entries) == 1
    assert rec_seq.stop_reason == RecoveryStopReason.sequence_error_at(1, 0)

    # Tampered frame_crc32c in replay_manifest.
    manifest = ProjectManifest.new("J", 48_000, EdlFrameRate.FPS_24, 2)
    j_ok = AutosaveJournal.new()
    j_ok.append(JournalOpKind.ADD_LABEL, b"0.0\t1.0\tA\n", budget)
    bad_entry = j_ok.entries()[0]
    object.__setattr__(bad_entry, "frame_crc32c", bad_entry.frame_crc32c ^ 0xDEAD_BEEF)
    with raises(BundleError) as exc:
        AutosaveJournal.replay_manifest(manifest, [bad_entry], budget)
    assert exc.value.kind == "ChecksumMismatch"
    assert exc.value.seq == 0

    # Empty and wrong-type UpdateMetadata.
    j_empty = AutosaveJournal.new()
    j_empty.append(JournalOpKind.UPDATE_METADATA, b"{}", budget)
    with raises(BundleError):
        AutosaveJournal.replay_manifest(manifest, j_empty.entries(), budget)

    j_bad_type = AutosaveJournal.new()
    j_bad_type.append(
        JournalOpKind.UPDATE_METADATA,
        br'{"project_name":"Ok","tracks_count":true}',
        budget,
    )
    with raises(BundleError):
        AutosaveJournal.replay_manifest(manifest, j_bad_type.entries(), budget)

    with raises(BundleError) as exc:
        validate_journal_step_u64(
            MAX_JOURNAL_ENTRIES, MAX_JOURNAL_ENTRIES, MAX_JOURNAL_ENTRIES
        )
    assert exc.value.limit == "MAX_JOURNAL_ENTRIES"


def test_hostile_edl_and_audacity_interchange_inputs() -> None:
    budget = WorkBudget.new()

    for bad_edl in (
        "001 R1 A1 C 24:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 C 00:60:00:00 00:60:01:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 C 00:00:00:24 00:00:01:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 C 00:00:05:00 00:00:04:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:05:00 00:00:04:00\n",
        "001 R1 A1 C 00:00:00;00 00:00:01;00 00:00:00;00 00:00:01;00\n",
        "002 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n"
        "001 R1 A1 C 00:00:01:00 00:00:02:00 00:00:01:00 00:00:02:00\n",
        (
            "FCM: DROP FRAME\n"
            "001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n"
        ),
    ):
        with raises(BundleError):
            parse_cmx3600_edl(bad_edl, EdlFrameRate.FPS_24, budget)

    bad_df = (
        "FCM: DROP FRAME\n"
        "001 R1 A1 C 00:01:00;00 00:01:01;00 00:00:00;00 00:00:01;00\n"
    )
    with raises(BundleError):
        parse_cmx3600_edl(bad_df, EdlFrameRate.FPS_29_97, budget)

    long_line = f"TITLE: {'A' * (MAX_EDL_LINE_BYTES + 1)}\n"
    with raises(BundleError) as exc:
        parse_cmx3600_edl(long_line, EdlFrameRate.FPS_24, budget)
    assert exc.value.limit == "MAX_EDL_LINE_BYTES"

    huge_edl = " " * (MAX_EDL_BYTES + 1)
    with raises(BundleError) as exc:
        parse_cmx3600_edl(huge_edl, EdlFrameRate.FPS_24, budget)
    assert exc.value.limit == "MAX_EDL_BYTES"

    with raises(BundleError) as exc:
        validate_edl_label_bounds_u64(MAX_EDL_EVENTS + 1, 0)
    assert exc.value.limit == "MAX_EDL_EVENTS"

    # CWE-116 newline injection in reel / title rejected.
    with raises(BundleError):
        EdlEvent(
            event_num=1,
            reel="R1\n002 INJECTED",
            track="A1",
            edit_type=EdlEditType.cut(),
            transition_frames=0,
            src_in=Timecode(0, 0, 0, 0),
            src_out=Timecode(0, 0, 5, 0),
            rec_in=Timecode(0, 0, 0, 0),
            rec_out=Timecode(0, 0, 5, 0),
        )
    with raises(BundleError):
        EdlDocument(
            title="TITLE\uFEFF",
            frame_rate=EdlFrameRate.FPS_24,
            drop_frame=False,
            events=(),
        )

    # Audacity label hostile inputs.
    for bad_lbl in (
        "\n",
        "NaN\t1.0\tA\n",
        "0.0\tInf\tA\n",
        "-0.1\t1.0\tA\n",
        "-0.0\t1.0\tA\n",
        "1_0.0\t20.0\tA\n",
        "2.0\t1.0\tInverted\n",
        "2.0\t3.0\tFirst\n1.0\t2.0\tDecreasing\n",
        "0.0\t1.0\tExtra\tTab\n",
        "0.0\t1.0\n",
        "0.0\t1.0\tBad\x00Null\n",
        "0.0\t1.0\tlbl\u200B\n",
    ):
        with raises(BundleError):
            parse_audacity_labels(bad_lbl, budget)

    huge_lbl_text = f"0.0\t1.0\t{'x' * (MAX_LABEL_TEXT_BYTES + 1)}\n"
    with raises(BundleError) as exc:
        parse_audacity_labels(huge_lbl_text, budget)
    assert exc.value.limit == "MAX_LABEL_TEXT_BYTES"

    huge_lbl_file = " " * (MAX_LABEL_BYTES + 1)
    with raises(BundleError) as exc:
        parse_audacity_labels(huge_lbl_file, budget)
    assert exc.value.limit == "MAX_LABEL_BYTES"

    # Incremental scanner rejects > MAX_LABELS within MAX_LABEL_BYTES.
    too_many = "0.0\t1.0\tx\n" * (MAX_LABELS + 1)
    with raises(BundleError) as exc:
        parse_audacity_labels(too_many, budget)
    assert exc.value.limit == "MAX_LABELS"

    sub_lbl = AudacityLabel.create(1.0e-35, SUBNORMAL_THRESHOLD * 0.5, "tiny")
    assert sub_lbl.start_sec == 0.0 and sub_lbl.end_sec == 0.0
    fmt_sub = format_audacity_labels([sub_lbl], budget)
    assert parse_audacity_labels(fmt_sub, budget) == [sub_lbl]
    assert validate_project_name("ok") == "ok"


def test_hostile_work_budget_hardening_and_dataclass_validation() -> None:
    with raises(BundleError):
        WorkBudget.with_limits(MAX_WORK_BUDGET + 1, 1024)
    with raises(BundleError):
        WorkBudget.with_limits(1024, MAX_ALLOC_BYTES + 1)
    with raises(BundleError):
        WorkBudget(True, 1024)  # type: ignore[arg-type]
    with raises(BundleError):
        WorkBudget(1024, False)  # type: ignore[arg-type]
    with raises(BundleError):
        WorkBudget(-1, 1024)
    with raises(BundleError):
        resolve_work_budget("not-a-budget")  # type: ignore[arg-type]

    # Exhausting budget zeros _remaining = 0 and never rolls back spent work.
    tight = WorkBudget.with_limits(5, 1024)
    validate_relative_path("a/b.wav", tight)
    spent_before = tight.spent_work()
    assert spent_before >= 2
    with raises(BundleError) as exc:
        parse_json_budgeted(br'{"a":[1,2,3,4,5,6]}', tight)
    assert exc.value.kind == "WorkBudgetExhausted"
    assert tight.remaining() == 0
    assert tight.spent_work() >= spent_before

    tight_alloc = WorkBudget.with_limits(100_000, 64)
    parse_json_budgeted(b'"hello"', tight_alloc)
    alloc_before = tight_alloc.alloc_used()
    assert alloc_before > 0
    with raises(BundleError) as exc:
        parse_json_budgeted(f'"{"z" * 128}"'.encode("ascii"), tight_alloc)
    assert exc.value.limit == "MAX_ALLOC_BYTES"
    assert tight_alloc.remaining_alloc() == 0
    assert tight_alloc.alloc_used() == tight_alloc.max_alloc_bytes()
    assert tight_alloc.alloc_used() >= alloc_before

    # __post_init__ checks across all public dataclasses.
    with raises(BundleError):
        AudacityLabel(math.nan, 1.0, "x")
    with raises(BundleError):
        AudacityLabel(True, 1.0, "x")  # type: ignore[arg-type]
    with raises(BundleError):
        AudacityLabel(1.0, 0.5, "bad")
    with raises(BundleError):
        Timecode(True, 0, 0, 0)  # type: ignore[arg-type]
    with raises(BundleError):
        Timecode(24, 0, 0, 0)
    with raises(BundleError):
        EdlEditType("Wipe", True)  # type: ignore[arg-type]
    with raises(BundleError):
        CanonicalRelPath("../evil")
    with raises(BundleError):
        ManifestByteCount(0)
    with raises(BundleError):
        ManifestByteCount(True)  # type: ignore[arg-type]
    with raises(BundleError):
        AssetCount(MAX_ASSETS + 1)
    with raises(BundleError):
        JournalStep(0, 1)
    with raises(BundleError):
        ChainStep(0)
    with raises(BundleError):
        PathBounds(1, 2)
    with raises(BundleError):
        BudgetStep(MAX_WORK_BUDGET, 1)
    with raises(BundleError):
        JournalEntry(0, JournalOpKind.ADD_LABEL, b"x", b"\x00" * 32, b"\x00" * 32, True)  # type: ignore[arg-type]
    with raises(BundleError):
        RecoveryStopReason("Bogus")
    with raises(BundleError):
        JournalRecovery(
            (),
            b"\x00" * 32,
            MAX_JOURNAL_BYTES + 1,
            RecoveryStopReason.clean_eof(),
        )
    with raises(BundleError):
        validate_manifest_bytes_u64(0)
    with raises(BundleError):
        validate_path_bounds_u64(10, 20, 1)
    with raises(BundleError):
        verify_chain_step_u64(1, 2, 0, 0)
    with raises(BundleError):
        validate_work_budget_u64(U64_MAX, 1, 100)
    with raises(BundleError):
        validate_alloc_budget_u64(100, 1, 100)
    with raises(BundleError):
        format_cmx3600_edl("bad")  # type: ignore[arg-type]
    with raises(BundleError):
        validate_manifest_bytes_u64(True)  # type: ignore[arg-type]
    assert MAX_TRACKS == 4096


def test_hostile_coverage_edge_cases() -> None:
    from audio_project_bundle import (
        crc32c_update,
        decode_hex_digest,
        encode_hex_lower,
        is_forbidden_control_or_bidi,
        is_windows_reserved_device_name,
        validate_asset_id,
        validate_bytes_input,
        validate_non_symlink_metadata,
        validate_sample_rate,
        validate_sequence_bounds,
        validate_str_utf8_bounded,
        validate_u32,
        validate_u64,
    )

    budget = WorkBudget.new()

    # Budget negative & check_available exhaustion paths
    with raises(BundleError):
        WorkBudget(100, -1)
    b_chk = WorkBudget.with_limits(5, 10)
    with raises(BundleError):
        b_chk.check_available(-1, 0)
    with raises(BundleError):
        b_chk.check_available(0, -1)
    with raises(BundleError):
        b_chk.charge(-1)
    with raises(BundleError):
        b_chk.charge_alloc(-1)
    with raises(BundleError) as exc:
        b_chk.check_available(6, 0)
    assert exc.value.kind == "WorkBudgetExhausted"
    assert b_chk.remaining_work() == 0
    b_chk2 = WorkBudget.with_limits(100, 10)
    with raises(BundleError) as exc:
        b_chk2.check_available(0, 11)
    assert exc.value.limit == "MAX_ALLOC_BYTES"
    assert b_chk2.remaining_alloc() == 0

    # Checksum error paths
    with raises(BundleError):
        encode_hex_lower(b"short")
    with raises(BundleError):
        decode_hex_digest(123)
    with raises(BundleError):
        decode_hex_digest("abc")
    with raises(BundleError):
        decode_hex_digest("g" * 64)
    with raises(BundleError):
        crc32c_update(-1, b"abc")

    # Error helper paths
    with raises(BundleError):
        validate_u64("x", -1)
    with raises(BundleError):
        validate_u64("x", U64_MAX + 1)
    with raises(BundleError):
        validate_u32("x", -1)
    with raises(BundleError):
        validate_u32("x", 1 << 32)
    with raises(BundleError):
        validate_bytes_input("not-bytes")
    with raises(BundleError):
        validate_bytes_input(memoryview(b"abcd").cast("H"))
    with raises(BundleError):
        validate_str_utf8_bounded("s", 123, 10, "MAX_PATH_BYTES")
    with raises(BundleError):
        validate_str_utf8_bounded("s", "\uD800", 10, "MAX_PATH_BYTES")
    with raises(BundleError):
        validate_str_utf8_bounded("s", "\u266b\u266b", 4, "MAX_PATH_BYTES")
    with raises(BundleError):
        validate_sequence_bounds("str", "MAX_ASSETS", 10)
    with raises(BundleError):
        validate_sequence_bounds([1, 2, 3], "MAX_ASSETS", 2)
    with raises(BundleError):
        validate_sample_rate(4_000)
    with raises(BundleError):
        validate_asset_id("")
    with raises(BundleError):
        validate_asset_id("bad id")
    with raises(BundleError):
        validate_asset_id("..")
    assert is_forbidden_control_or_bidi("\uD800")
    with raises(BundleError):
        validate_project_name("")
    with raises(BundleError):
        validate_project_name("bad\u202E")

    # Path guard error paths
    with raises(BundleError):
        is_windows_reserved_device_name(123)  # type: ignore[arg-type]
    with raises(BundleError):
        validate_non_symlink_metadata(123)
    with raises(BundleError):
        validate_non_symlink_metadata("audio_pcm", is_symlink="yes")
    with raises(BundleError):
        validate_non_symlink_metadata("audio_pcm", has_symlink_target="yes")
    with raises(BundleError):
        validate_non_symlink_metadata("audio_pcm", has_symlink_target=True)
    with raises(BundleError):
        validate_relative_path(123, budget)  # type: ignore[arg-type]
    with raises(BundleError):
        validate_relative_path("audio/a\u00A0b.wav", budget)

    # Warrant edge cases
    with raises(BundleError):
        ManifestByteCount(MAX_MANIFEST_BYTES + 1)
    with raises(BundleError):
        JournalStep(MAX_JOURNAL_ENTRIES, 0)
    with raises(BundleError):
        PathBounds(0, 1)
    with raises(BundleError):
        PathBounds(MAX_PATH_BYTES + 1, 1)
    with raises(BundleError):
        PathBounds(10, MAX_PATH_SEGMENTS + 1)
    with raises(BundleError):
        validate_manifest_bytes_u64(MAX_MANIFEST_BYTES + 1)
    with raises(BundleError) as exc:
        validate_asset_budget_u64(U64_MAX, 1)
    assert exc.value.kind == "ArithmeticOverflow"
    with raises(BundleError) as exc:
        validate_journal_step_u64(0, U64_MAX, U64_MAX)
    assert exc.value.kind == "ArithmeticOverflow"
    with raises(BundleError):
        verify_chain_step_u64(0, 0, MAX_JOURNAL_ENTRIES, MAX_JOURNAL_ENTRIES)
    with raises(BundleError):
        validate_work_budget_u64(0, 1, MAX_WORK_BUDGET + 1)
    with raises(BundleError) as exc:
        validate_work_budget_u64(10, U64_MAX, 100)
    assert exc.value.kind == "ArithmeticOverflow"
    with raises(BundleError):
        validate_work_budget_u64(50, 51, 100)
    with raises(BundleError):
        validate_alloc_budget_u64(0, 1, MAX_ALLOC_BYTES + 1)
    with raises(BundleError):
        validate_alloc_budget_u64(200, 1, 100)
    with raises(BundleError) as exc:
        validate_alloc_budget_u64(10, U64_MAX, 100)
    assert exc.value.kind == "ArithmeticOverflow"
    with raises(BundleError):
        validate_edl_label_bounds_u64(0, MAX_LABELS + 1)

    # JSON edge cases: truncated/invalid escapes, bad UTF-8, key types, int range
    for bad_j in (
        br'"\u12"',
        br'"\u123Z"',
        br'"\x41"',
        b'"\\',
        b'"\x80"',
        b'"\xc2"',
        b'"\xf0\x28\x8c\xbc"',
        b"-",
        b"x",
        b"tru",
        b"fals",
        b"nul",
        b'{"a"',
        b"[1",
        b"[1 2]",
        b'{"a":1 "b":2}',
        b'{"a" 1}',
        b'{"a":1,"a":2,"c":3}',
        f'"{ "a" * MAX_JSON_STRING_BYTES }\\n"'.encode(),
        ("1" * 513).encode(),
        b"9" * 320,
    ):
        with raises(BundleError):
            parse_json_budgeted(bad_j, budget)
    with raises(BundleError):
        serialize_canonical_json_budgeted(1 << 64, budget)
    with raises(BundleError):
        serialize_canonical_json_budgeted("\uD800", budget)
    with raises(BundleError):
        serialize_canonical_json_budgeted({"k": "\uD800"}, budget)
    with raises(BundleError):
        serialize_canonical_json_budgeted({"\uD800": 1}, budget)
    with raises(BundleError):
        serialize_canonical_json_budgeted("a" * (MAX_JSON_STRING_BYTES + 1), budget)

    # Manifest & AssetRef error paths
    with raises(BundleError):
        AssetKind.parse(123)
    with raises(BundleError):
        AssetKind.parse("unknown_kind")
    with raises(BundleError):
        AssetRef.from_json_value([], budget)
    with raises(BundleError):
        AssetRef.from_json_value({"unknown": 1}, budget)
    with raises(BundleError):
        AssetRef.from_json_value({"asset_id": 1}, budget)
    with raises(BundleError):
        AssetRef.from_json_value({"asset_id": "a", "kind": "audio_pcm"}, budget)
    with raises(BundleError):
        AssetRef.from_json_value(
            {
                "asset_id": "a",
                "kind": "audio_pcm",
                "rel_path": "a/b.wav",
                "byte_len": True,
            },
            budget,
        )
    with raises(BundleError):
        AssetRef.from_json_value(
            {
                "asset_id": "a",
                "kind": "audio_pcm",
                "rel_path": "a/b.wav",
                "byte_len": 1,
            },
            budget,
        )
    a1 = AssetRef.from_bytes(
        "a1", AssetKind.AUDIO_PCM, "a/1.wav", b"1", budget
    )
    a1_dup_path = AssetRef.from_bytes(
        "a2", AssetKind.AUDIO_PCM, "a/1.wav", b"1", budget
    )
    m_dup = ProjectManifest.new("D", 48_000, EdlFrameRate.FPS_24, 1)
    m_dup.add_asset(a1, budget)
    with raises(BundleError):
        m_dup.add_asset(a1, budget)
    with raises(BundleError):
        m_dup.add_asset(a1_dup_path, budget)
    with raises(BundleError):
        m_dup.remove_asset("missing", budget)
    with raises(BundleError):
        m_dup.remove_asset(123, budget)  # type: ignore[arg-type]
    with raises(BundleError):
        m_dup.get_asset(123)  # type: ignore[arg-type]
    with raises(BundleError):
        ProjectManifest("P", 48_000, EdlFrameRate.FPS_24, 1, schema_version="bad")
    with raises(BundleError):
        ProjectManifest("P", 48_000, "24", 1)  # type: ignore[arg-type]
    with raises(BundleError):
        ProjectManifest("P", 48_000, EdlFrameRate.FPS_24, -1)
    with raises(BundleError):
        ProjectManifest("P", 48_000, EdlFrameRate.FPS_24, MAX_TRACKS + 1)
    with raises(BundleError):
        ProjectManifest("P", 48_000, EdlFrameRate.FPS_24, 1, assets=["bad"])  # type: ignore[list-item]
    with raises(BundleError):
        ProjectManifest("P", 48_000, EdlFrameRate.FPS_24, 1, labels=["bad"])  # type: ignore[list-item]
    with raises(BundleError):
        ProjectManifest("P", 48_000, EdlFrameRate.FPS_24, 1, edl="bad")  # type: ignore[arg-type]
    with raises(BundleError):
        ProjectManifest.from_json_bytes(b"[]", budget)
    with raises(BundleError):
        ProjectManifest.from_json_bytes(b'{"bad_key":1}', budget)
    with raises(BundleError):
        ProjectManifest.from_json_bytes(b'{"schema_version":1}', budget)
    with raises(BundleError):
        ProjectManifest.from_json_bytes(b'{"schema_version":"wrong"}', budget)
    with raises(BundleError):
        ProjectManifest.from_json_bytes(
            f'{{"schema_version":"{SCHEMA_VERSION}","project_name":1}}'.encode(),
            budget,
        )
    with raises(BundleError):
        ProjectManifest.from_json_bytes(
            f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P","sample_rate_hz":true}}'.encode(),
            budget,
        )
    with raises(BundleError):
        ProjectManifest.from_json_bytes(
            (
                f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P",'
                f'"sample_rate_hz":{1 << 33}}}'
            ).encode(),
            budget,
        )
    with raises(BundleError):
        ProjectManifest.from_json_bytes(
            (
                f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P",'
                f'"sample_rate_hz":48000,"tracks_count":{MAX_TRACKS + 1}}}'
            ).encode(),
            budget,
        )
    with raises(BundleError):
        ProjectManifest.from_json_bytes(
            f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"tracks_count":1,"assets":"nope"}}'.encode(),
            budget,
        )
    with raises(BundleError):
        ProjectManifest.from_json_bytes(
            f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"tracks_count":1,"assets":[],"labels":1}}'.encode(),
            budget,
        )
    with raises(BundleError):
        ProjectManifest.from_json_bytes(
            f'{{"schema_version":"{SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"tracks_count":1,"assets":[],"edl":1}}'.encode(),
            budget,
        )

    # Interchange edge cases
    with raises(BundleError):
        EdlFrameRate.parse_label(24)
    with raises(BundleError):
        EdlFrameRate.parse_label("120")
    with raises(BundleError):
        Timecode.create(0, 0, 0, 0, "24", False)  # type: ignore[arg-type]
    with raises(BundleError):
        Timecode.create(0, 0, 0, 0, EdlFrameRate.FPS_24, "no")  # type: ignore[arg-type]
    with raises(BundleError):
        Timecode.create(0, 0, 0, 0, EdlFrameRate.FPS_24, True)
    with raises(BundleError):
        Timecode.parse("bad", EdlFrameRate.FPS_24, False, 1)
    with raises(BundleError):
        Timecode.parse("00:00:00:0\u00e9", EdlFrameRate.FPS_24, False, 1)
    with raises(BundleError):
        Timecode.parse("00-00:00:00", EdlFrameRate.FPS_24, False, 1)
    with raises(BundleError):
        Timecode.parse("00:00:00:XX", EdlFrameRate.FPS_24, False, 1)
    with raises(BundleError):
        EdlEditType("Bogus")
    with raises(BundleError):
        EdlEditType("Wipe", 1000)
    with raises(BundleError):
        EdlEditType("Cut", 1)
    tc0 = Timecode(0, 0, 0, 0)
    tc1 = Timecode(0, 0, 1, 0)
    with raises(BundleError):
        EdlEvent(0, "R1", "A1", EdlEditType.cut(), 0, tc0, tc1, tc0, tc1)
    with raises(BundleError):
        EdlEvent(1, "R1", "A1", EdlEditType.cut(), 1, tc0, tc1, tc0, tc1)
    with raises(BundleError):
        EdlEvent(1, "R1", "A1", EdlEditType.dissolve(), 0, tc0, tc1, tc0, tc1)
    with raises(BundleError):
        EdlEvent(1, "R1", "A1", EdlEditType.key(), 10000, tc0, tc1, tc0, tc1)
    with raises(BundleError):
        EdlEvent(1, "R1", "bad*", EdlEditType.cut(), 0, tc0, tc1, tc0, tc1)
    with raises(BundleError):
        EdlEvent(1, "R1", "A1", EdlEditType.cut(), 0, tc0, tc1, tc0, tc1, clip_name="")
    with raises(BundleError):
        EdlEvent(1, "R1", "A1", EdlEditType.cut(), 0, tc0, tc1, tc0, tc1, comment="\n")
    with raises(BundleError):
        parse_cmx3600_edl("001 R1 A1 C 00:00:00:00\n", EdlFrameRate.FPS_24, budget)
    with raises(BundleError):
        parse_cmx3600_edl(
            (
                "001 R1 A1 C 00:00:00:00 00:00:01:00 "
                "00:00:00:00 00:00:01:00\nFCM: NON-DROP FRAME\n"
            ),
            EdlFrameRate.FPS_24,
            budget,
        )
    with raises(BundleError):
        parse_cmx3600_edl("FCM: BOGUS\n", EdlFrameRate.FPS_24, budget)
    with raises(BundleError):
        parse_cmx3600_edl("* COMMENT: EARLY\n", EdlFrameRate.FPS_24, budget)
    for bad_ev_line in (
        "001 R1 A1 D 000 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 W001 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
        "001 R1 A1 X 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
        (
            "001 R1 A1 C 00:00:00:00 00:00:01:00 "
            "00:00:00:00 00:00:01:00 extra\n"
        ),
        (
            "001 R1\u00A0A1 C 00:00:00:00 00:00:01:00 "
            "00:00:00:00 00:00:01:00\n"
        ),
    ):
        with raises(BundleError):
            parse_cmx3600_edl(bad_ev_line, EdlFrameRate.FPS_24, budget)
    with raises(BundleError):
        format_audacity_labels(["not-a-label"], budget)  # type: ignore[list-item]
    with raises(BundleError):
        format_audacity_labels(
            [AudacityLabel.create(2.0, 3.0, "a"), AudacityLabel.create(1.0, 2.0, "b")],
            budget,
        )

    # Journal edge cases
    j = AutosaveJournal.new()
    with raises(BundleError):
        j.append("bad-op", b"x", budget)  # type: ignore[arg-type]
    with raises(BundleError):
        AutosaveJournal.replay_manifest("not-manifest", [], budget)  # type: ignore[arg-type]
    with raises(BundleError):
        AutosaveJournal.replay_manifest(m_dup, ["not-entry"], budget)  # type: ignore[list-item]
    for bad_op, bad_pl in (
        (JournalOpKind.REMOVE_ASSET, b"\xff"),
        (JournalOpKind.UPDATE_METADATA, b"[]"),
        (JournalOpKind.UPDATE_METADATA, b'{"unknown":1}'),
        (JournalOpKind.UPDATE_METADATA, b'{"project_name":1}'),
        (
            JournalOpKind.UPDATE_METADATA,
            f'{{"tracks_count":{MAX_TRACKS + 1}}}'.encode(),
        ),
        (JournalOpKind.ADD_LABEL, b"\xff"),
        (JournalOpKind.UPDATE_EDL, b"\xff"),
    ):
        jt = AutosaveJournal.new()
        jt.append(bad_op, bad_pl, budget)
        with raises(BundleError):
            AutosaveJournal.replay_manifest(m_dup, jt.entries(), budget)


def test_hostile_journal_and_edl_deep_branches() -> None:
    import struct

    from audio_project_bundle import (
        MAX_ASSET_BYTES,
        compute_asset_binding_sha256,
        validate_relative_path,
    )

    budget = WorkBudget.new()
    rp = validate_relative_path("a/b.wav", budget)
    with raises(BundleError):
        compute_asset_binding_sha256("a", "not-rel", 1, b"\x00" * 32)  # type: ignore[arg-type]
    with raises(BundleError):
        compute_asset_binding_sha256("a", rp, MAX_ASSET_BYTES + 1, b"\x00" * 32)
    with raises(BundleError):
        compute_asset_binding_sha256("a", rp, 1, b"short")
    with raises(BundleError):
        verify_asset_bytes("not-asset", b"1", budget)  # type: ignore[arg-type]

    # Key edit with transition frames + comment in EDL + replay_manifest with edl
    edl_txt = (
        "TITLE: KTEST\n"
        "FCM: NON-DROP FRAME\n"
        "001 AX1 A1 K 012 00:00:00:00 00:00:02:00 00:00:00:00 00:00:02:00\n"
        "* COMMENT: KEY NOTE\n"
    )
    edl = parse_cmx3600_edl(edl_txt, EdlFrameRate.FPS_24, budget)
    assert edl.events[0].transition_frames == 12
    fmt_edl = format_cmx3600_edl(edl, budget)
    assert parse_cmx3600_edl(fmt_edl, EdlFrameRate.FPS_24, budget) == edl

    m_edl = ProjectManifest(
        project_name="WithEdl",
        sample_rate_hz=48_000,
        frame_rate=EdlFrameRate.FPS_24,
        tracks_count=2,
        edl=edl,
        labels=[AudacityLabel.create(0.0, 1.0, "Start")],
    )
    j = AutosaveJournal.new()
    j.append(JournalOpKind.ADD_LABEL, b"1.0\t2.0\tNext\n", budget)
    replayed = AutosaveJournal.replay_manifest(m_edl, j.entries(), budget)
    assert len(replayed.labels) == 2

    # Out-of-order AddLabel rejected in replay_manifest
    j_ooo = AutosaveJournal.new()
    j_ooo.append(JournalOpKind.ADD_LABEL, b"0.0\t0.5\tEarly\n", budget)
    m_late = ProjectManifest(
        project_name="Late",
        sample_rate_hz=48_000,
        frame_rate=EdlFrameRate.FPS_24,
        tracks_count=1,
        labels=[AudacityLabel.create(5.0, 6.0, "Late")],
    )
    with raises(BundleError):
        AutosaveJournal.replay_manifest(m_late, j_ooo.entries(), budget)

    # Corrupt op_kind, payload_len, prev_chain_sha256, and entry_sha256 in wire bytes
    wire = bytearray(j.encode_bytes(budget))
    bad_op = bytearray(wire)
    bad_op[6 + 8] = 99
    assert (
        AutosaveJournal.recover_from_bytes(bad_op, budget).stop_reason
        == RecoveryStopReason.corrupt_entry_at(0)
    )
    bad_plen = bytearray(wire)
    struct.pack_into("<I", bad_plen, 6 + 9, 999_999)
    assert (
        AutosaveJournal.recover_from_bytes(bad_plen, budget).stop_reason
        == RecoveryStopReason.corrupt_entry_at(0)
    )
    bad_prev = bytearray(wire)
    bad_prev[6 + 13] ^= 0xFF
    assert (
        AutosaveJournal.recover_from_bytes(bad_prev, budget).stop_reason
        == RecoveryStopReason.corrupt_entry_at(0)
    )
    # Tamper entry_sha256 AND recompute frame CRC so entry_sha256 check fires
    from audio_project_bundle import crc32c

    bad_esha = bytearray(wire)
    bad_esha[6 + 45] ^= 0xFF
    new_crc = crc32c(bytes(bad_esha[6 : 6 + 77]) + bytes(bad_esha[6 + 81 :]))
    struct.pack_into("<I", bad_esha, 6 + 77, new_crc)
    assert (
        AutosaveJournal.recover_from_bytes(bad_esha, budget).stop_reason
        == RecoveryStopReason.corrupt_entry_at(0)
    )

    # JournalEntry.__post_init__ rejects forged checksums directly (F15)
    e0 = j.entries()[0]
    with raises(BundleError) as exc:
        JournalEntry(
            e0.seq,
            e0.op_kind,
            e0.payload,
            e0.prev_chain_sha256,
            e0.entry_sha256,
            e0.frame_crc32c ^ 1,
        )
    assert exc.value.kind == "ChecksumMismatch"
    with raises(BundleError) as exc:
        JournalEntry(
            e0.seq,
            e0.op_kind,
            e0.payload,
            e0.prev_chain_sha256,
            b"\xAA" * 32,
            e0.frame_crc32c,
        )
    assert exc.value.kind == "ChecksumMismatch"

    # encode_bytes also detects post-construction tampered entry fields
    tampered_crc = JournalEntry(
        e0.seq,
        e0.op_kind,
        e0.payload,
        e0.prev_chain_sha256,
        e0.entry_sha256,
        e0.frame_crc32c,
    )
    object.__setattr__(tampered_crc, "frame_crc32c", e0.frame_crc32c ^ 1)
    j_bad_crc = AutosaveJournal.new()
    j_bad_crc._entries.append(tampered_crc)
    with raises(BundleError) as exc:
        j_bad_crc.encode_bytes(budget)
    assert exc.value.kind == "ChecksumMismatch"

    tampered_sha = JournalEntry(
        e0.seq,
        e0.op_kind,
        e0.payload,
        e0.prev_chain_sha256,
        e0.entry_sha256,
        e0.frame_crc32c,
    )
    object.__setattr__(tampered_sha, "entry_sha256", b"\xAA" * 32)
    j_bad_sha = AutosaveJournal.new()
    j_bad_sha._entries.append(tampered_sha)
    with raises(BundleError):
        j_bad_sha.encode_bytes(budget)


def test_hostile_round1_f11_f12_f13_f14_f15_regressions() -> None:
    from audio_project_bundle import (
        MAX_EDL_BYTES,
        EdlFrameRate,
        ProjectManifest,
        Timecode,
        is_forbidden_control_or_bidi,
        parse_audacity_labels,
        parse_cmx3600_edl,
    )

    # F11: WorkBudget syncs spent_work/alloc_used when exhausted
    wb = WorkBudget(100, 1_000)
    wb.charge(40)
    with raises(BundleError):
        wb.charge(70)
    assert wb.remaining_work() == 0
    assert wb.spent_work() == 100
    wb.charge_alloc(400)
    with raises(BundleError):
        wb.charge_alloc(700)
    assert wb.remaining_alloc() == 0
    assert wb.alloc_used() == 1_000
    with raises(BundleError) as exc:
        wb.charge_alloc(1)
    assert exc.value.actual == 1_001

    # F12: parse_cmx3600_edl & parse_audacity_labels charge WorkBudget per line
    with raises(BundleError) as exc:
        parse_cmx3600_edl(
            "\n" * MAX_EDL_BYTES, EdlFrameRate.FPS_30, WorkBudget(300_000)
        )
    assert exc.value.kind == "WorkBudgetExhausted"
    with raises(BundleError):
        parse_audacity_labels("0.0\t1.0\ta\n" * 20, WorkBudget(15))

    # F13: Timecode.to_frame_count & format_canonical validate fps, bool & SMPTE bounds
    tc = Timecode(0, 0, 0, 0)
    with raises(BundleError):
        tc.to_frame_count("30", False)  # type: ignore[arg-type]
    with raises(BundleError):
        tc.to_frame_count(EdlFrameRate.FPS_29_97, 1)  # type: ignore[arg-type]
    with raises(BundleError):
        tc.format_canonical(1)  # type: ignore[arg-type]
    with raises(BundleError):
        Timecode(0, 0, 0, 50).to_frame_count(EdlFrameRate.FPS_24, False)
    with raises(BundleError):
        tc.to_frame_count(EdlFrameRate.FPS_24, True)

    # F14: ProjectManifest.to_canonical_json_bytes resists post-init mutation
    pm = ProjectManifest.new("demo", 48_000, EdlFrameRate.FPS_24, 2)
    pm.frame_rate = "24"  # type: ignore[assignment]
    with raises(BundleError):
        pm.to_canonical_json_bytes()
    pm2 = ProjectManifest.new("demo", 48_000, EdlFrameRate.FPS_24, 2)
    pm2.assets.append("bad")  # type: ignore[arg-type]
    with raises(BundleError):
        pm2.to_canonical_json_bytes()
    pm3 = ProjectManifest.new("demo", 48_000, EdlFrameRate.FPS_24, 2)
    pm3.edl = "bad"  # type: ignore[assignment]
    with raises(BundleError):
        pm3.to_canonical_json_bytes()

    # F15: is_forbidden_control_or_bidi rejects empty/multi-char/non-str
    for bad_ch in ("", "ab", 123):
        with raises(BundleError):
            is_forbidden_control_or_bidi(bad_ch)  # type: ignore[arg-type]


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests with the TAP v14 suite."""
    register_module_tests(suite, "hostile", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
