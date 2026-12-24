"""Unit tests for audio-project-bundle (AUD10)."""

from __future__ import annotations

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_project_bundle import (
    SCHEMA_VERSION,
    AssetKind,
    AssetRef,
    AutosaveJournal,
    BundleError,
    CanonicalRelPath,
    EdlDocument,
    EdlEditType,
    EdlEvent,
    EdlFrameRate,
    JournalOpKind,
    ProjectManifest,
    RecoveryStopReason,
    Sha256Hasher,
    Timecode,
    WorkBudget,
    crc32c,
    crc32c_budgeted,
    decode_hex_digest,
    encode_hex_lower,
    format_audacity_labels,
    format_cmx3600_edl,
    parse_audacity_labels,
    parse_cmx3600_edl,
    parse_json_budgeted,
    serialize_canonical_json_budgeted,
    sha256_bytes,
    sha256_hex,
    sha256_hex_budgeted,
    validate_alloc_budget_u64,
    validate_asset_budget_u64,
    validate_edl_label_bounds_u64,
    validate_journal_step_u64,
    validate_manifest_bytes_u64,
    validate_path_bounds_u64,
    validate_relative_path,
    validate_work_budget_u64,
    verify_asset_bytes,
    verify_chain_step_u64,
)


def test_sha256_and_crc32c_vectors() -> None:
    assert (
        sha256_hex(b"")
        == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    )
    assert (
        sha256_hex(b"abc")
        == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    )
    assert (
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")
        == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    )

    h = Sha256Hasher()
    h.update(b"abcd")
    mid = h.finalize()
    assert mid == sha256_bytes(b"abcd")
    h.update(b"bcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")
    assert encode_hex_lower(h.finalize()) == (
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    )
    assert decode_hex_digest(encode_hex_lower(mid)) == mid

    budget = WorkBudget.new()
    assert sha256_hex_budgeted(b"abc", budget) == sha256_hex(b"abc")
    assert crc32c(b"123456789") == 0xE306_9283
    assert crc32c_budgeted(b"123456789", budget) == 0xE306_9283


def test_canonical_manifest_roundtrip_and_order_independence() -> None:
    budget = WorkBudget.new()
    clip_a = b"RIFF_PCM_CLIP_A"
    clip_b = b"RIFF_PCM_CLIP_B_LONGER"

    asset_a = AssetRef.from_bytes(
        "clip_a",
        AssetKind.AUDIO_PCM,
        "audio/takes/clip_a.wav",
        clip_a,
        budget,
    )
    asset_b = AssetRef.from_bytes(
        "clip_b",
        AssetKind.AUDIO_PCM,
        "audio/takes/clip_b.wav",
        clip_b,
        budget,
    )

    m1 = ProjectManifest.new("Session 1", 48_000, EdlFrameRate.FPS_24, 4)
    m1.add_asset(asset_a, budget)
    m1.add_asset(asset_b, budget)

    m2 = ProjectManifest.new("Session 1", 48_000, EdlFrameRate.FPS_24, 4)
    m2.add_asset(asset_b, budget)
    m2.add_asset(asset_a, budget)

    b1 = m1.to_canonical_json_bytes(budget)
    b2 = m2.to_canonical_json_bytes(budget)
    assert b1 == b2
    assert m1.manifest_sha256(budget) == m2.manifest_sha256(budget)

    parsed = ProjectManifest.from_json_bytes(b1, budget)
    assert parsed == m1
    assert parsed.schema_version == SCHEMA_VERSION
    assert parsed.get_asset("clip_a") == asset_a
    assert parsed.get_asset("missing") is None
    verify_asset_bytes(asset_a, clip_a, budget)

    removed = parsed.remove_asset("clip_a", budget)
    assert removed == asset_a
    assert parsed.get_asset("clip_a") is None


def test_json_canon_roundtrip_and_escaping() -> None:
    budget = WorkBudget.new()
    payload = {
        "z": [True, False, None, -42, (1 << 64) - 1, -0.0, 3.25],
        "a": "hello\b\f\n\r\t\"\\/\x01\u266b\U0001D11E",
        "empty_obj": {},
        "empty_arr": [],
    }
    raw = serialize_canonical_json_budgeted(payload, budget)
    parsed = parse_json_budgeted(raw, budget)
    assert isinstance(parsed, dict)
    assert list(parsed.keys()) == ["a", "empty_arr", "empty_obj", "z"]
    assert parsed["a"] == payload["a"]
    assert parsed["z"][5] == 0.0
    assert str(parsed["z"][5]) == "0.0"
    assert serialize_canonical_json_budgeted(parsed, budget) == raw

    # Unicode surrogate pair \uD834\uDD1E -> U+1D11E
    surr = parse_json_budgeted(br'"\uD834\uDD1E"', budget)
    assert surr == "\U0001D11E"


def test_path_guard_valid_paths() -> None:
    budget = WorkBudget.new()
    p = validate_relative_path("audio/takes/clip 01.wav", budget)
    assert p.as_str() == "audio/takes/clip 01.wav"
    assert str(p) == "audio/takes/clip 01.wav"
    assert p.segments() == ("audio", "takes", "clip 01.wav")
    p2 = CanonicalRelPath.parse("midi/lead_line.mid", budget)
    assert p2.segments() == ("midi", "lead_line.mid")


def test_journal_append_strict_verify_replay_and_prefix_recovery() -> None:
    budget = WorkBudget.new()
    manifest = ProjectManifest.new("Autosave", 48_000, EdlFrameRate.FPS_30, 2)
    snap = manifest.to_canonical_json_bytes(budget)

    asset = AssetRef.from_bytes(
        "vox_1",
        AssetKind.AUDIO_PCM,
        "vocals/take1.wav",
        b"pcm-audio-data",
        budget,
    )
    asset_json = serialize_canonical_json_budgeted(asset.to_json_value(), budget)

    j = AutosaveJournal.new()
    assert j.head_sha256() == b"\x00" * 32
    j.append(JournalOpKind.CHECKPOINT_MANIFEST, snap, budget)
    j.append(JournalOpKind.ADD_ASSET, asset_json, budget)
    j.append(JournalOpKind.ADD_LABEL, b"0.5\t1.25\tVerse 1\n", budget)
    j.append(
        JournalOpKind.UPDATE_METADATA,
        br'{"project_name":"Renamed","tracks_count":8}',
        budget,
    )
    j.append(
        JournalOpKind.UPDATE_EDL,
        (
            b"TITLE: E1\nFCM: NON-DROP FRAME\n"
            b"001 AX1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n"
        ),
        budget,
    )
    j.append(JournalOpKind.REMOVE_ASSET, b"vox_1", budget)

    raw = j.encode_bytes(budget)
    verified = AutosaveJournal.verify_bytes_strict(raw, budget)
    assert verified.entries() == j.entries()
    assert verified.head_sha256() == j.head_sha256()

    replayed = AutosaveJournal.replay_manifest(
        manifest, verified.entries(), budget
    )
    assert replayed.project_name == "Renamed"
    assert replayed.tracks_count == 8
    assert replayed.assets == []
    assert len(replayed.labels) == 1
    assert replayed.edl is not None
    assert len(replayed.edl.events) == 1

    # Replay without leading checkpoint clones base manifest.
    j_inc = AutosaveJournal.new()
    j_inc.append(JournalOpKind.ADD_ASSET, asset_json, budget)
    replayed_inc = AutosaveJournal.replay_manifest(
        manifest, j_inc.entries(), budget
    )
    assert len(replayed_inc.assets) == 1
    assert manifest.assets == []

    # Truncate inside the last entry -> strict fails, recover returns valid prefix.
    truncated = raw[:-5]
    with raises(BundleError):
        AutosaveJournal.verify_bytes_strict(truncated, budget)
    rec = AutosaveJournal.recover_from_bytes(truncated, budget)
    assert len(rec.entries) == 5
    assert rec.stop_reason == RecoveryStopReason.truncated_tail()
    recovered = AutosaveJournal.replay_manifest(manifest, rec.entries, budget)
    assert recovered.get_asset("vox_1") is not None


def test_edl_and_audacity_roundtrip() -> None:
    budget = WorkBudget.new()
    edl_text = (
        "TITLE: REEL TEST\n"
        "FCM: NON-DROP FRAME\n"
        "001  AX1      AA/V C        00:00:00:00 00:00:10:00 01:00:00:00 01:00:10:00\n"
        "* FROM CLIP NAME: DRUMS.WAV\n"
        "* COMMENT: KEEP TAKE\n"
        "002  AX2      A1   D    024 00:00:10:00 00:00:20:00 01:00:10:00 01:00:20:00\n"
        "003  AX3      V    W045 012 00:00:20:00 00:00:30:00 01:00:20:00 01:00:30:00\n"
        "004  AX4      V    K        00:00:30:00 00:00:40:00 01:00:30:00 01:00:40:00\n"
    )
    edl = parse_cmx3600_edl(edl_text, EdlFrameRate.FPS_24, budget)
    assert len(edl.events) == 4
    assert edl.events[0].clip_name == "DRUMS.WAV"
    assert edl.events[0].comment == "KEEP TAKE"
    assert edl.events[2].edit_type == EdlEditType.wipe(45)
    assert edl.events[3].edit_type == EdlEditType.key()
    formatted = format_cmx3600_edl(edl, budget)
    reparsed = parse_cmx3600_edl(formatted, EdlFrameRate.FPS_24, budget)
    assert reparsed == edl

    # 29.97 drop-frame timecode check
    tc_df = Timecode.create(0, 1, 0, 2, EdlFrameRate.FPS_29_97, drop_frame=True)
    assert tc_df.format_canonical(True) == "00:01:00;02"
    assert tc_df.to_frame_count(EdlFrameRate.FPS_29_97, True) == 1800
    doc_df = EdlDocument(
        title="DF_TEST",
        frame_rate=EdlFrameRate.FPS_29_97,
        drop_frame=True,
        events=(
            EdlEvent(
                event_num=1,
                reel="R1",
                track="A1",
                edit_type=EdlEditType.cut(),
                transition_frames=0,
                src_in=Timecode(0, 0, 0, 0),
                src_out=tc_df,
                rec_in=Timecode(0, 0, 0, 0),
                rec_out=tc_df,
            ),
        ),
    )
    df_txt = format_cmx3600_edl(doc_df, budget)
    assert parse_cmx3600_edl(df_txt, EdlFrameRate.FPS_29_97, budget) == doc_df

    assert parse_audacity_labels("", budget) == []
    labels_txt = "0.0\t1.5\tIntro\n1.5\t4.25\tChorus\n"
    labels = parse_audacity_labels(labels_txt, budget)
    assert len(labels) == 2
    formatted_lbl = format_audacity_labels(labels, budget)
    assert parse_audacity_labels(formatted_lbl, budget) == labels


def test_warrant_ops_smoke() -> None:
    assert validate_manifest_bytes_u64(4096).bytes == 4096
    assert validate_asset_budget_u64(100, 5).assets == 105
    js = validate_journal_step_u64(10, 10, 10)
    assert js.count_after == 11 and js.next_seq == 11
    assert verify_chain_step_u64(12345, 12345, 7, 7).next_seq == 8
    pb = validate_path_bounds_u64(12, 2, 8)
    assert pb.path_bytes == 12 and pb.segments == 2
    wb = validate_work_budget_u64(100, 50, 1000)
    assert wb.used_after == 150 and wb.remaining == 850
    ab = validate_alloc_budget_u64(1024, 512, 4096)
    assert ab.used_after == 1536 and ab.remaining == 2560
    assert validate_edl_label_bounds_u64(100, 200) == (100, 200)

    # Budget accessors & manifest with embedded labels/edl roundtrip
    b = WorkBudget.new()
    assert b.max_work() == b.limit()
    assert b.max_alloc_bytes() > 0
    assert b.remaining_work() == b.max_work()
    b.check_available(1, 1)

    m_full = ProjectManifest(
        project_name="Full",
        sample_rate_hz=44_100,
        frame_rate=EdlFrameRate.FPS_25,
        tracks_count=2,
        labels=[parse_audacity_labels("0.0\t1.0\tA\n", b)[0]],
        edl=parse_cmx3600_edl(
            "TITLE: T\n001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
            EdlFrameRate.FPS_25,
            b,
        ),
    )
    raw_full = m_full.to_canonical_json_bytes(b)
    assert ProjectManifest.from_json_bytes(raw_full, b) == m_full


def register_tests(suite: Suite) -> None:
    """Register all unit tests with the TAP v14 suite."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
