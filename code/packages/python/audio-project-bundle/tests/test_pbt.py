"""Deterministic SplitMix64 property-based tests for audio-project-bundle (AUD10)."""

from __future__ import annotations

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_project_bundle import (
    MAX_ALLOC_BYTES,
    MAX_ASSETS,
    MAX_EDL_EVENTS,
    MAX_JOURNAL_ENTRIES,
    MAX_JSON_DEPTH,
    MAX_LABELS,
    MAX_MANIFEST_BYTES,
    MAX_PATH_BYTES,
    MAX_PATH_SEGMENTS,
    MAX_SEGMENT_BYTES,
    MAX_WORK_BUDGET,
    U64_MAX,
    AssetKind,
    AssetRef,
    AudacityLabel,
    AutosaveJournal,
    BundleError,
    EdlDocument,
    EdlEditType,
    EdlEvent,
    EdlFrameRate,
    JournalOpKind,
    JsonValue,
    ProjectManifest,
    RecoveryStopReason,
    Sha256Hasher,
    Timecode,
    WorkBudget,
    format_audacity_labels,
    format_cmx3600_edl,
    parse_audacity_labels,
    parse_cmx3600_edl,
    parse_json_budgeted,
    serialize_canonical_json_budgeted,
    sha256_bytes,
    validate_alloc_budget_u64,
    validate_asset_budget_u64,
    validate_edl_label_bounds_u64,
    validate_journal_step_u64,
    validate_manifest_bytes_u64,
    validate_path_bounds_u64,
    validate_work_budget_u64,
    verify_asset_bytes,
    verify_chain_step_u64,
)

_MASK64: int = (1 << 64) - 1
_IDENT_ALPHABET: str = "abcdefghijklmnopqrstuvwxyz0123456789_"


class SplitMix64:
    """Deterministic 64-bit PRNG (no ``random`` dependency)."""

    __slots__ = ("state",)

    def __init__(self, seed: int) -> None:
        self.state = seed & _MASK64

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _MASK64
        return z ^ (z >> 31)

    def bounded(self, n: int) -> int:
        if n <= 1:
            return 0
        threshold = ((-n) & _MASK64) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n


def _gen_ident(rng: SplitMix64, length: int) -> str:
    return "".join(
        _IDENT_ALPHABET[rng.bounded(len(_IDENT_ALPHABET))]
        for _ in range(length)
    )


def _gen_json_value(rng: SplitMix64, depth: int) -> JsonValue:
    max_kind = 5 if depth + 1 >= MAX_JSON_DEPTH else 7
    choice = rng.bounded(max_kind)
    if choice == 0:
        return None
    if choice == 1:
        return rng.bounded(2) == 1
    if choice == 2:
        return (rng.next_u64() % 2_000_000) - 1_000_000
    if choice == 3:
        v = rng.bounded(10_000) / 100.0
        return 0.0 if v == 0.0 else v
    if choice == 4:
        return _gen_ident(rng, rng.bounded(16))
    if choice == 5:
        count = rng.bounded(5)
        return [_gen_json_value(rng, depth + 1) for _ in range(count)]
    count = rng.bounded(5)
    out: dict[str, JsonValue] = {}
    for i in range(count):
        k = f"k_{i}_{_gen_ident(rng, 4)}"
        out[k] = _gen_json_value(rng, depth + 1)
    return out


def test_pbt_canonical_json_roundtrip_and_idempotence() -> None:
    rng = SplitMix64(0x4155_4431_305F_4A53)
    for _ in range(250):
        budget = WorkBudget.new()
        val = _gen_json_value(rng, 0)
        b1 = serialize_canonical_json_budgeted(val, budget)
        parsed = parse_json_budgeted(b1, budget)
        b2 = serialize_canonical_json_budgeted(parsed, budget)
        assert b1 == b2
        assert parsed == val


def test_pbt_sha256_streaming_vs_oneshot() -> None:
    rng = SplitMix64(0x5348_4132_3536_5042)
    for _ in range(200):
        length = rng.bounded(512)
        data = bytes(rng.bounded(256) for _ in range(length))
        oneshot = sha256_bytes(data)
        h = Sha256Hasher()
        pos = 0
        while pos < length:
            step = 1 + rng.bounded(max(1, min(64, length - pos)))
            h.update(data[pos : pos + step])
            pos += step
        assert h.finalize() == oneshot


def test_pbt_journal_replay_equivalence_and_crash_prefix_recovery() -> None:
    rng = SplitMix64(0x4A4F_5552_4E41_4C31)
    for trial in range(40):
        budget = WorkBudget.new()
        base = ProjectManifest.new("Base", 48_000, EdlFrameRate.FPS_24, 2)
        oracle = ProjectManifest(
            project_name=base.project_name,
            sample_rate_hz=base.sample_rate_hz,
            frame_rate=base.frame_rate,
            tracks_count=base.tracks_count,
        )
        journal = AutosaveJournal.new()
        snap = oracle.to_canonical_json_bytes(budget)
        journal.append(JournalOpKind.CHECKPOINT_MANIFEST, snap, budget)

        next_asset_id = 0
        last_label_time = 0.0
        steps = 5 + rng.bounded(15)
        for step in range(steps):
            op = rng.bounded(5)
            if op == 0:
                aid = f"clip_{next_asset_id}"
                next_asset_id += 1
                rel = f"audio/s_{trial}_{step}/{aid}.wav"
                payload = bytes(
                    rng.bounded(256) for _ in range(16 + rng.bounded(64))
                )
                asset = AssetRef.from_bytes(
                    aid, AssetKind.AUDIO_PCM, rel, payload, budget
                )
                verify_asset_bytes(asset, payload, budget)
                asset_json = serialize_canonical_json_budgeted(
                    asset.to_json_value(), budget
                )
                oracle.add_asset(asset, budget)
                journal.append(JournalOpKind.ADD_ASSET, asset_json, budget)
            elif op == 1 and oracle.assets:
                pick = rng.bounded(len(oracle.assets))
                aid = oracle.assets[pick].asset_id
                oracle.remove_asset(aid, budget)
                journal.append(
                    JournalOpKind.REMOVE_ASSET, aid.encode("ascii"), budget
                )
            elif op == 2:
                new_name = f"Proj_{trial}_{step}"
                new_tracks = 1 + rng.bounded(32)
                oracle.project_name = new_name
                oracle.tracks_count = new_tracks
                meta = (
                    f'{{"project_name":"{new_name}","tracks_count":{new_tracks}}}'
                ).encode()
                journal.append(JournalOpKind.UPDATE_METADATA, meta, budget)
            elif op == 3:
                dt = (1 + rng.bounded(100)) / 10.0
                start = last_label_time + dt
                end = start + (1 + rng.bounded(50)) / 10.0
                last_label_time = start
                lbl = AudacityLabel.create(start, end, f"L{step}")
                line = format_audacity_labels([lbl], budget).encode("utf-8")
                oracle.labels.append(lbl)
                journal.append(JournalOpKind.ADD_LABEL, line, budget)
            else:
                snap = oracle.to_canonical_json_bytes(budget)
                journal.append(JournalOpKind.CHECKPOINT_MANIFEST, snap, budget)

        wire = journal.encode_bytes(budget)
        strict = AutosaveJournal.verify_bytes_strict(wire, budget)
        replayed = AutosaveJournal.replay_manifest(
            base, strict.entries(), budget
        )
        assert (
            replayed.to_canonical_json_bytes(budget)
            == oracle.to_canonical_json_bytes(budget)
        )

        cut = 6 + rng.bounded(len(wire) - 6)
        rec = AutosaveJournal.recover_from_bytes(wire[:cut], budget)
        assert len(rec.entries) < len(journal.entries())
        assert rec.entries == journal.entries()[: len(rec.entries)]
        assert rec.stop_reason != RecoveryStopReason.clean_eof()


def test_pbt_edl_and_audacity_roundtrip() -> None:
    rng = SplitMix64(0x4544_4C5F_4C41_424C)
    rates = tuple(EdlFrameRate)
    for trial in range(120):
        budget = WorkBudget.new()
        fps = rates[rng.bounded(len(rates))]
        drop_frame = fps.supports_drop_frame() and (rng.bounded(2) == 1)
        nominal = fps.nominal_fps()

        def gen_tc(
            min_frames: int | None,
            _fps: EdlFrameRate = fps,
            _df: bool = drop_frame,
            _nom: int = nominal,
        ) -> Timecode:
            while True:
                h = rng.bounded(4)
                m = rng.bounded(60)
                s = rng.bounded(60)
                f = rng.bounded(_nom)
                try:
                    tc = Timecode.create(h, m, s, f, _fps, _df)
                except BundleError:
                    continue
                if min_frames is None or tc.to_frame_count(_fps, _df) >= min_frames:
                    return tc

        n_events = 1 + rng.bounded(10)
        events: list[EdlEvent] = []
        for i in range(n_events):
            src_in = gen_tc(None)
            src_out = gen_tc(src_in.to_frame_count(fps, drop_frame))
            rec_in = gen_tc(None)
            rec_out = gen_tc(rec_in.to_frame_count(fps, drop_frame))
            kind = rng.bounded(3)
            if kind == 0:
                et = EdlEditType.cut()
                tf = 0
            elif kind == 1:
                et = EdlEditType.dissolve()
                tf = 1 + rng.bounded(60)
            else:
                et = EdlEditType.wipe(1 + rng.bounded(99))
                tf = 1 + rng.bounded(60)
            events.append(
                EdlEvent(
                    event_num=i + 1,
                    reel=f"R{rng.bounded(999):03d}",
                    track="AA/V",
                    edit_type=et,
                    transition_frames=tf,
                    src_in=src_in,
                    src_out=src_out,
                    rec_in=rec_in,
                    rec_out=rec_out,
                    clip_name=f"CLIP_{trial}_{i}.WAV" if rng.bounded(2) else None,
                )
            )
        doc = EdlDocument(
            title=f"SESSION_{trial}",
            frame_rate=fps,
            drop_frame=drop_frame,
            events=tuple(events),
        )
        edl_txt = format_cmx3600_edl(doc, budget)
        assert parse_cmx3600_edl(edl_txt, fps, budget) == doc

        n_lbl = rng.bounded(12)
        labels: list[AudacityLabel] = []
        cur_t = 0.0
        for idx in range(n_lbl):
            cur_t += rng.bounded(50) / 10.0
            end_t = cur_t + rng.bounded(50) / 10.0
            labels.append(AudacityLabel.create(cur_t, end_t, f"Tag_{trial}_{idx}"))
        lbl_txt = format_audacity_labels(labels, budget)
        assert parse_audacity_labels(lbl_txt, budget) == labels


def test_pbt_warrant_exact_domain_oracles() -> None:
    rng = SplitMix64(0x5741_5252_414E_5431)
    for _ in range(300):
        # 1. validate_manifest_bytes_u64
        m_len = rng.bounded(MAX_MANIFEST_BYTES + 500)
        if m_len == 0 or m_len > MAX_MANIFEST_BYTES:
            with raises(BundleError):
                validate_manifest_bytes_u64(m_len)
        else:
            assert validate_manifest_bytes_u64(m_len).bytes == m_len

        # 2. validate_asset_budget_u64
        cur_a = rng.bounded(MAX_ASSETS + 100)
        delta_a = rng.bounded(200)
        asum = cur_a + delta_a
        if asum > U64_MAX or asum > MAX_ASSETS:
            with raises(BundleError):
                validate_asset_budget_u64(cur_a, delta_a)
        else:
            assert validate_asset_budget_u64(cur_a, delta_a).assets == asum

        # 3. validate_journal_step_u64
        cur_j = rng.bounded(MAX_JOURNAL_ENTRIES + 20)
        exp_s = rng.bounded(MAX_JOURNAL_ENTRIES + 20)
        ent_s = (
            rng.bounded(MAX_JOURNAL_ENTRIES + 20)
            if rng.bounded(4) == 0
            else exp_s
        )
        if cur_j >= MAX_JOURNAL_ENTRIES or ent_s != exp_s:
            with raises(BundleError):
                validate_journal_step_u64(cur_j, exp_s, ent_s)
        else:
            step = validate_journal_step_u64(cur_j, exp_s, ent_s)
            assert step.count_after == cur_j + 1
            assert step.next_seq == exp_s + 1

        # 4. verify_chain_step_u64
        t1 = rng.next_u64()
        t2 = (t1 ^ 1) if rng.bounded(3) == 0 else t1
        s1 = rng.bounded(MAX_JOURNAL_ENTRIES + 10)
        s2 = (s1 + 1) if rng.bounded(4) == 0 else s1
        if s1 != s2 or t1 != t2 or s1 >= MAX_JOURNAL_ENTRIES:
            with raises(BundleError):
                verify_chain_step_u64(t1, t2, s1, s2)
        else:
            assert verify_chain_step_u64(t1, t2, s1, s2).next_seq == s1 + 1

        # 5. validate_path_bounds_u64
        pb = rng.bounded(MAX_PATH_BYTES + 20)
        segs = rng.bounded(MAX_PATH_SEGMENTS + 5)
        msb = rng.bounded(MAX_SEGMENT_BYTES + 20)
        ok_path = (
            pb >= 1
            and segs >= 1
            and msb >= 1
            and pb <= MAX_PATH_BYTES
            and segs <= MAX_PATH_SEGMENTS
            and msb <= MAX_SEGMENT_BYTES
            and pb >= 2 * segs - 1
            and msb <= pb
        )
        if ok_path:
            res_p = validate_path_bounds_u64(pb, segs, msb)
            assert res_p.path_bytes == pb and res_p.segments == segs
        else:
            with raises(BundleError):
                validate_path_bounds_u64(pb, segs, msb)

        # 6. validate_work_budget_u64
        max_w = rng.bounded(MAX_WORK_BUDGET + 100)
        spent = rng.bounded(max_w + 50)
        charge = rng.bounded(500)
        if max_w > MAX_WORK_BUDGET or spent > max_w or spent + charge > max_w:
            with raises(BundleError):
                validate_work_budget_u64(spent, charge, max_w)
        else:
            wb = validate_work_budget_u64(spent, charge, max_w)
            assert wb.used_after == spent + charge
            assert wb.used_after + wb.remaining == max_w

        # 7. validate_alloc_budget_u64
        max_a = rng.bounded(MAX_ALLOC_BYTES + 100)
        used = rng.bounded(max_a + 50)
        cbytes = rng.bounded(500)
        if max_a > MAX_ALLOC_BYTES or used > max_a or used + cbytes > max_a:
            with raises(BundleError):
                validate_alloc_budget_u64(used, cbytes, max_a)
        else:
            ab = validate_alloc_budget_u64(used, cbytes, max_a)
            assert ab.used_after == used + cbytes
            assert ab.used_after + ab.remaining == max_a

        # 8. validate_edl_label_bounds_u64
        edl = rng.bounded(MAX_EDL_EVENTS + 20)
        lbl = rng.bounded(MAX_LABELS + 20)
        if edl <= MAX_EDL_EVENTS and lbl <= MAX_LABELS:
            assert validate_edl_label_bounds_u64(edl, lbl) == (edl, lbl)
        else:
            with raises(BundleError):
                validate_edl_label_bounds_u64(edl, lbl)


def register_tests(suite: Suite) -> None:
    """Register all PBT tests with the TAP v14 suite."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
