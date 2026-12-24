"""Zero-regex linear-time CMX 3600 EDL and Audacity Label Track (``.txt``)
interchange parsers and formatters (``AUD10``).

- **CMX 3600 EDL**: validates SMPTE ``HH:MM:SS:FF`` (or ``;FF`` for 29.97
  drop-frame) timecodes at ``24 / 25 / 29.97 / 30 / 48 / 50 / 60`` fps,
  monotonic event numbers, edit types (``C``, ``D``, ``Wnnn``, ``K``),
  ``src_out >= src_in``, ``rec_out >= rec_in``, strict **CWE-116** injection
  resistance on formatting, and bounded line/event/byte counts via incremental
  line scanning (``find("\\n", pos)``).
- **Audacity Label Track (``.txt``)**: parses strict
  ``start_sec\\tend_sec\\tlabel`` lines via incremental ``find("\\n", pos)``
  scanning with finite non-negative non-decreasing timestamps,
  ``end_sec >= start_sec``, subnormal FTZ canonicalization, control/BIDI-free
  label text, and bounded entry/byte counts.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from audio_project_bundle.budget import WorkBudget, resolve_work_budget
from audio_project_bundle.error import (
    MAX_EDL_BYTES,
    MAX_EDL_EVENTS,
    MAX_EDL_LINE_BYTES,
    MAX_LABEL_BYTES,
    MAX_LABEL_TEXT_BYTES,
    MAX_LABEL_TIME_SEC,
    MAX_LABELS,
    SUBNORMAL_THRESHOLD,
    BundleError,
    is_forbidden_control_or_bidi,
    validate_int_no_bool,
    validate_sequence_bounds,
    validate_str_utf8_bounded,
)


class EdlFrameRate(Enum):
    """Validated CMX 3600 EDL frame rates."""

    FPS_24 = "24"
    FPS_25 = "25"
    FPS_29_97 = "29.97"
    FPS_30 = "30"
    FPS_48 = "48"
    FPS_50 = "50"
    FPS_60 = "60"

    @classmethod
    def parse_label(cls, s: object) -> EdlFrameRate:
        """Parse canonical frame rate label."""
        if not isinstance(s, str):
            raise BundleError.invalid_input(
                "frame_rate", f"expected str, got {type(s).__name__}"
            )
        for member in cls:
            if member.value == s:
                return member
        raise BundleError.invalid_input(
            "frame_rate", f"unsupported frame rate '{s}'"
        )

    def as_str(self) -> str:
        """Return canonical string label for JSON and diagnostic serialization."""
        return self.value

    def nominal_fps(self) -> int:
        """Return nominal integer frames per second (``29.97`` -> ``30``)."""
        if self is EdlFrameRate.FPS_24:
            return 24
        if self is EdlFrameRate.FPS_25:
            return 25
        if self in (EdlFrameRate.FPS_29_97, EdlFrameRate.FPS_30):
            return 30
        if self is EdlFrameRate.FPS_48:
            return 48
        if self is EdlFrameRate.FPS_50:
            return 50
        return 60

    def supports_drop_frame(self) -> bool:
        """Return ``True`` iff SMPTE drop-frame timecode is valid."""
        return self is EdlFrameRate.FPS_29_97


def _parse_two_digits(hi: int, lo: int, line: int) -> int:
    if not (0x30 <= hi <= 0x39 and 0x30 <= lo <= 0x39):
        raise BundleError.malformed_exchange(
            line, "non-digit character in timecode"
        )
    return (hi - 0x30) * 10 + (lo - 0x30)


@dataclass(frozen=True, slots=True, order=True)
class Timecode:
    """Validated SMPTE timecode ``HH:MM:SS:FF`` (or ``;FF`` for 29.97 DF)."""

    hours: int
    minutes: int
    seconds: int
    frames: int

    def __post_init__(self) -> None:
        hh = validate_int_no_bool("hours", self.hours)
        mm = validate_int_no_bool("minutes", self.minutes)
        ss = validate_int_no_bool("seconds", self.seconds)
        ff = validate_int_no_bool("frames", self.frames)
        if (
            hh < 0
            or hh > 23
            or mm < 0
            or mm > 59
            or ss < 0
            or ss > 59
            or ff < 0
            or ff >= 60
        ):
            raise BundleError.invalid_input(
                "timecode",
                f"{hh:02d}:{mm:02d}:{ss:02d}:{ff:02d} out of SMPTE bounds",
            )

    @classmethod
    def create(
        cls,
        hours: int,
        minutes: int,
        seconds: int,
        frames: int,
        fps: EdlFrameRate,
        drop_frame: bool = False,
    ) -> Timecode:
        """Construct and validate a :class:`Timecode` at ``fps`` / ``drop_frame``."""
        if not isinstance(fps, EdlFrameRate):
            raise BundleError.invalid_input(
                "fps", f"expected EdlFrameRate, got {type(fps).__name__}"
            )
        if not isinstance(drop_frame, bool):
            raise BundleError.invalid_input(
                "drop_frame",
                f"expected bool, got {type(drop_frame).__name__}",
            )
        hh = validate_int_no_bool("hours", hours)
        mm = validate_int_no_bool("minutes", minutes)
        ss = validate_int_no_bool("seconds", seconds)
        ff = validate_int_no_bool("frames", frames)
        if drop_frame and not fps.supports_drop_frame():
            raise BundleError.invalid_input(
                "drop_frame",
                "drop-frame timecode is only valid at 29.97 fps",
            )
        if (
            hh < 0
            or hh > 23
            or mm < 0
            or mm > 59
            or ss < 0
            or ss > 59
            or ff < 0
            or ff >= fps.nominal_fps()
        ):
            raise BundleError.invalid_input(
                "timecode",
                (
                    f"{hh:02d}:{mm:02d}:{ss:02d}:{ff:02d} out of bounds "
                    f"for {fps.as_str()} fps"
                ),
            )
        if drop_frame and ss == 0 and (mm % 10 != 0) and ff < 2:
            raise BundleError.invalid_input(
                "timecode",
                "invalid dropped frame 00/01 at non-tenth minute in 29.97 DF",
            )
        return cls(hh, mm, ss, ff)

    @classmethod
    def parse(
        cls,
        s: str,
        fps: EdlFrameRate,
        drop_frame: bool,
        line: int,
    ) -> Timecode:
        """Parse ``HH:MM:SS:FF`` (or ``HH:MM:SS;FF``) without regex."""
        if not isinstance(s, str) or len(s) != 11:
            raise BundleError.malformed_exchange(
                line, "timecode must be exactly 11 chars (HH:MM:SS:FF)"
            )
        try:
            b = s.encode("ascii")
        except UnicodeEncodeError as exc:
            raise BundleError.malformed_exchange(
                line, "non-ASCII character in timecode"
            ) from exc
        if len(b) != 11:
            raise BundleError.malformed_exchange(
                line, "timecode must be exactly 11 chars (HH:MM:SS:FF)"
            )
        sep_ff = ord(";") if drop_frame else ord(":")
        if b[2] != 0x3A or b[5] != 0x3A or b[8] not in (0x3A, sep_ff):
            raise BundleError.malformed_exchange(
                line, "invalid timecode separator"
            )
        if not drop_frame and b[8] == 0x3B:
            raise BundleError.malformed_exchange(
                line, "semicolon drop-frame timecode used in non-drop EDL"
            )
        hh = _parse_two_digits(b[0], b[1], line)
        mm = _parse_two_digits(b[3], b[4], line)
        ss = _parse_two_digits(b[6], b[7], line)
        ff = _parse_two_digits(b[9], b[10], line)
        try:
            return cls.create(hh, mm, ss, ff, fps, drop_frame)
        except BundleError as exc:
            raise BundleError.malformed_exchange(
                line, "timecode field out of valid SMPTE bounds"
            ) from exc

    def to_frame_count(self, fps: EdlFrameRate, drop_frame: bool) -> int:
        """Convert to exact monotonic frame index from ``00:00:00:00``."""
        if not isinstance(drop_frame, bool):
            raise BundleError.invalid_input(
                "drop_frame",
                f"expected bool, got {type(drop_frame).__name__}",
            )
        Timecode.create(
            self.hours, self.minutes, self.seconds, self.frames, fps, drop_frame
        )
        nominal = fps.nominal_fps()
        total_minutes = self.hours * 60 + self.minutes
        raw = (total_minutes * 60 + self.seconds) * nominal + self.frames
        if drop_frame and fps.supports_drop_frame():
            dropped = 2 * (total_minutes - (total_minutes // 10))
            return max(0, raw - dropped)
        return raw

    def format_canonical(self, drop_frame: bool) -> str:
        """Format as canonical ``HH:MM:SS:FF`` (or ``HH:MM:SS;FF`` for DF)."""
        if not isinstance(drop_frame, bool):
            raise BundleError.invalid_input(
                "drop_frame",
                f"expected bool, got {type(drop_frame).__name__}",
            )
        sep = ";" if drop_frame else ":"
        return (
            f"{self.hours:02d}:{self.minutes:02d}:{self.seconds:02d}"
            f"{sep}{self.frames:02d}"
        )


@dataclass(frozen=True, slots=True)
class EdlEditType:
    """Supported CMX 3600 edit types (``Cut``, ``Dissolve``, ``Wipe``, ``Key``)."""

    kind: str
    wipe_code: int | None = None

    def __post_init__(self) -> None:
        if self.kind not in ("Cut", "Dissolve", "Wipe", "Key"):
            raise BundleError.invalid_input(
                "edit_type", f"unsupported edit type kind {self.kind!r}"
            )
        if self.kind == "Wipe":
            code = validate_int_no_bool("wipe_code", self.wipe_code)
            if code < 0 or code > 999:
                raise BundleError.malformed_exchange(
                    1, "wipe code must be in [0, 999]"
                )
        elif self.wipe_code is not None:
            raise BundleError.invalid_input(
                "wipe_code", "wipe_code is only valid for Wipe edit type"
            )

    @classmethod
    def cut(cls) -> EdlEditType:
        """Cut (``C``)."""
        return cls("Cut", None)

    @classmethod
    def dissolve(cls) -> EdlEditType:
        """Dissolve (``D``)."""
        return cls("Dissolve", None)

    @classmethod
    def wipe(cls, code: int) -> EdlEditType:
        """SMPTE wipe code (``W000``..``W999``)."""
        return cls("Wipe", code)

    @classmethod
    def key(cls) -> EdlEditType:
        """Key edit (``K``)."""
        return cls("Key", None)


def _validate_edl_text_field(
    s: object, max_len: int, line: int, reason: str
) -> str:
    if not isinstance(s, str):
        raise BundleError.malformed_exchange(line, reason)
    if not s or len(s) > max_len:
        raise BundleError.malformed_exchange(line, reason)
    try:
        encoded = s.encode("utf-8")
    except UnicodeEncodeError as exc:
        raise BundleError.malformed_exchange(line, reason) from exc
    if len(encoded) > max_len or any(is_forbidden_control_or_bidi(c) for c in s):
        raise BundleError.malformed_exchange(line, reason)
    return s


def _validate_reel_and_track(reel: object, track: object, line_no: int) -> None:
    if (
        not isinstance(reel, str)
        or not reel
        or len(reel) > 32
        or any(not (0x21 <= ord(c) <= 0x7E) for c in reel)
    ):
        raise BundleError.malformed_exchange(
            line_no, "invalid EDL reel identifier"
        )
    if (
        not isinstance(track, str)
        or not track
        or len(track) > 8
        or any(
            not (
                (0x30 <= ord(c) <= 0x39)
                or (0x41 <= ord(c) <= 0x5A)
                or (0x61 <= ord(c) <= 0x7A)
                or c in ("/", "_")
            )
            for c in track
        )
    ):
        raise BundleError.malformed_exchange(line_no, "invalid EDL track code")


@dataclass(frozen=True, slots=True)
class EdlEvent:
    """One validated CMX 3600 edit decision event."""

    event_num: int
    reel: str
    track: str
    edit_type: EdlEditType
    transition_frames: int
    src_in: Timecode
    src_out: Timecode
    rec_in: Timecode
    rec_out: Timecode
    clip_name: str | None = None
    comment: str | None = None

    def __post_init__(self) -> None:
        ev_num = validate_int_no_bool("event_num", self.event_num)
        if ev_num < 1 or ev_num > 999_999:
            raise BundleError.malformed_exchange(
                1, "EDL event numbers must be in 1..=999999"
            )
        _validate_reel_and_track(self.reel, self.track, 1)
        if not isinstance(self.edit_type, EdlEditType):
            raise BundleError.invalid_input(
                "edit_type",
                f"expected EdlEditType, got {type(self.edit_type).__name__}",
            )
        tf = validate_int_no_bool("transition_frames", self.transition_frames)
        if self.edit_type.kind == "Cut":
            if tf != 0:
                raise BundleError.malformed_exchange(
                    1, "cut event must have 0 transition frames"
                )
        elif self.edit_type.kind in ("Dissolve", "Wipe"):
            if tf < 1 or tf > 9_999:
                raise BundleError.malformed_exchange(
                    1, "transition frames must be in 1..=9999"
                )
        else:
            if tf < 0 or tf > 9_999:
                raise BundleError.malformed_exchange(
                    1, "key transition frames must be in 0..=9999"
                )
        for name, tc in (
            ("src_in", self.src_in),
            ("src_out", self.src_out),
            ("rec_in", self.rec_in),
            ("rec_out", self.rec_out),
        ):
            if not isinstance(tc, Timecode):
                raise BundleError.invalid_input(
                    name, f"expected Timecode, got {type(tc).__name__}"
                )
        if self.clip_name is not None:
            _validate_edl_text_field(
                self.clip_name, 256, 1, "invalid clip_name"
            )
        if self.comment is not None:
            _validate_edl_text_field(self.comment, 256, 1, "invalid comment")


def _validate_edl_event_for_doc(
    ev: EdlEvent,
    prev_num: int,
    fps: EdlFrameRate,
    drop_frame: bool,
    line_no: int,
) -> None:
    if not isinstance(ev, EdlEvent):
        raise BundleError.invalid_input(
            "events", f"expected EdlEvent, got {type(ev).__name__}"
        )
    if ev.event_num <= prev_num or ev.event_num > 999_999:
        raise BundleError.malformed_exchange(
            line_no,
            "EDL event numbers must be in 1..=999999 and strictly increasing",
        )
    for tc in (ev.src_in, ev.src_out, ev.rec_in, ev.rec_out):
        try:
            Timecode.create(
                tc.hours, tc.minutes, tc.seconds, tc.frames, fps, drop_frame
            )
        except BundleError as exc:
            raise BundleError.malformed_exchange(
                line_no, "timecode field out of valid SMPTE bounds"
            ) from exc
    if (
        ev.src_out.to_frame_count(fps, drop_frame)
        < ev.src_in.to_frame_count(fps, drop_frame)
        or ev.rec_out.to_frame_count(fps, drop_frame)
        < ev.rec_in.to_frame_count(fps, drop_frame)
    ):
        raise BundleError.malformed_exchange(
            line_no, "out-point timecode precedes in-point timecode"
        )


@dataclass(frozen=True, slots=True)
class EdlDocument:
    """Validated CMX 3600 EDL document."""

    title: str
    frame_rate: EdlFrameRate
    drop_frame: bool
    events: tuple[EdlEvent, ...]

    def __post_init__(self) -> None:
        _validate_edl_text_field(self.title, 256, 1, "invalid EDL title")
        if not isinstance(self.frame_rate, EdlFrameRate):
            raise BundleError.invalid_input(
                "frame_rate",
                f"expected EdlFrameRate, got {type(self.frame_rate).__name__}",
            )
        if not isinstance(self.drop_frame, bool):
            raise BundleError.invalid_input(
                "drop_frame",
                f"expected bool, got {type(self.drop_frame).__name__}",
            )
        if self.drop_frame and not self.frame_rate.supports_drop_frame():
            raise BundleError.invalid_input(
                "drop_frame", "drop-frame EDL requires 29.97 fps"
            )
        ev_seq = validate_sequence_bounds(
            self.events, "MAX_EDL_EVENTS", MAX_EDL_EVENTS
        )
        norm_events: list[EdlEvent] = []
        prev_num = 0
        for idx, ev in enumerate(ev_seq):
            assert isinstance(ev, EdlEvent) or True
            _validate_edl_event_for_doc(
                ev,  # type: ignore[arg-type]
                prev_num,
                self.frame_rate,
                self.drop_frame,
                idx + 1,
            )
            assert isinstance(ev, EdlEvent)
            prev_num = ev.event_num
            norm_events.append(ev)
        object.__setattr__(self, "events", tuple(norm_events))


def _split_ascii_ws(s: str, line_no: int) -> list[str]:
    tokens: list[str] = []
    n = len(s)
    pos = 0
    while pos < n:
        while pos < n and s[pos] in (" ", "\t"):
            pos += 1
        if pos >= n:
            break
        start = pos
        while pos < n and s[pos] not in (" ", "\t"):
            if s[pos].isspace():
                raise BundleError.malformed_exchange(
                    line_no, "non-ASCII whitespace in EDL line"
                )
            pos += 1
        tokens.append(s[start:pos])
        if len(tokens) > 9:
            raise BundleError.malformed_exchange(
                line_no, "expected 8 or 9 tokens in EDL event line"
            )
    return tokens


def _parse_ascii_uint(
    tok: str, max_len: int, line_no: int, reason: str
) -> int:
    if not tok or len(tok) > max_len:
        raise BundleError.malformed_exchange(line_no, reason)
    val = 0
    for ch in tok:
        code = ord(ch)
        if not (0x30 <= code <= 0x39):
            raise BundleError.malformed_exchange(line_no, reason)
        val = val * 10 + (code - 0x30)
    return val


def _parse_transition_dur(tok: str, line: int) -> int:
    dur = _parse_ascii_uint(tok, 4, line, "invalid transition frame duration")
    if dur == 0:
        raise BundleError.malformed_exchange(
            line, "transition duration must be >= 1"
        )
    return dur


def parse_cmx3600_edl(
    text: str,
    frame_rate: EdlFrameRate,
    budget: WorkBudget | None = None,
) -> EdlDocument:
    """Parse CMX 3600 EDL text in linear time via incremental line scanning."""
    b = resolve_work_budget(budget)
    b.charge(1)
    if not isinstance(frame_rate, EdlFrameRate):
        raise BundleError.invalid_input(
            "frame_rate",
            f"expected EdlFrameRate, got {type(frame_rate).__name__}",
        )
    encoded = validate_str_utf8_bounded(
        "edl", text, MAX_EDL_BYTES, "MAX_EDL_BYTES"
    )
    scan_work = max(1, (len(encoded) + 15) // 16)
    b.charge(scan_work)

    title = "UNTITLED"
    drop_frame = False
    saw_event = False
    prev_event_num = 0
    events: list[EdlEvent] = []

    pos = 0
    n = len(text)
    line_no = 0
    while pos <= n:
        b.charge(1)
        nl = text.find("\n", pos)
        line_end = n if nl < 0 else nl
        line_no += 1
        raw_line = text[pos:line_end]
        line = raw_line[:-1] if raw_line.endswith("\r") else raw_line
        if len(line) > MAX_EDL_LINE_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_EDL_LINE_BYTES", len(line), MAX_EDL_LINE_BYTES
            )
        line_bytes = len(line.encode("utf-8"))
        if line_bytes > MAX_EDL_LINE_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_EDL_LINE_BYTES", line_bytes, MAX_EDL_LINE_BYTES
            )
        if any(is_forbidden_control_or_bidi(c) and c != "\t" for c in line):
            raise BundleError.malformed_exchange(
                line_no, "control or BIDI character in EDL line"
            )
        trimmed = line.strip(" \t")
        if trimmed:
            if trimmed.startswith("TITLE:"):
                t = trimmed[6:].strip(" \t")
                title = _validate_edl_text_field(
                    t, 256, line_no, "invalid TITLE header"
                )
            elif trimmed.startswith("FCM:"):
                if saw_event:
                    raise BundleError.malformed_exchange(
                        line_no, "FCM header must precede EDL events"
                    )
                fcm_val = trimmed[4:].strip(" \t")
                if fcm_val == "DROP FRAME":
                    if not frame_rate.supports_drop_frame():
                        raise BundleError.malformed_exchange(
                            line_no, "DROP FRAME requires 29.97 fps"
                        )
                    drop_frame = True
                elif fcm_val == "NON-DROP FRAME":
                    drop_frame = False
                else:
                    raise BundleError.malformed_exchange(
                        line_no, "invalid FCM value"
                    )
            elif trimmed.startswith("*"):
                if not events:
                    raise BundleError.malformed_exchange(
                        line_no, "comment line precedes first EDL event"
                    )
                comment_body = trimmed[1:].strip(" \t")
                last = events[-1]
                if comment_body.startswith("FROM CLIP NAME:"):
                    c = _validate_edl_text_field(
                        comment_body[15:].strip(" \t"),
                        256,
                        line_no,
                        "invalid FROM CLIP NAME",
                    )
                    events[-1] = EdlEvent(
                        event_num=last.event_num,
                        reel=last.reel,
                        track=last.track,
                        edit_type=last.edit_type,
                        transition_frames=last.transition_frames,
                        src_in=last.src_in,
                        src_out=last.src_out,
                        rec_in=last.rec_in,
                        rec_out=last.rec_out,
                        clip_name=c,
                        comment=last.comment,
                    )
                elif comment_body.startswith("COMMENT:"):
                    c = _validate_edl_text_field(
                        comment_body[8:].strip(" \t"),
                        256,
                        line_no,
                        "invalid COMMENT",
                    )
                    events[-1] = EdlEvent(
                        event_num=last.event_num,
                        reel=last.reel,
                        track=last.track,
                        edit_type=last.edit_type,
                        transition_frames=last.transition_frames,
                        src_in=last.src_in,
                        src_out=last.src_out,
                        rec_in=last.rec_in,
                        rec_out=last.rec_out,
                        clip_name=last.clip_name,
                        comment=c,
                    )
            else:
                if len(events) >= MAX_EDL_EVENTS:
                    raise BundleError.limit_exceeded(
                        "MAX_EDL_EVENTS", len(events) + 1, MAX_EDL_EVENTS
                    )
                tokens = _split_ascii_ws(trimmed, line_no)
                if len(tokens) not in (8, 9):
                    raise BundleError.malformed_exchange(
                        line_no, "expected 8 or 9 tokens in EDL event line"
                    )
                event_num = _parse_ascii_uint(
                    tokens[0], 6, line_no, "invalid EDL event number"
                )
                if event_num == 0 or event_num <= prev_event_num:
                    raise BundleError.malformed_exchange(
                        line_no,
                        "EDL event numbers must be positive and strictly increasing",
                    )
                prev_event_num = event_num
                reel = tokens[1]
                track = tokens[2]
                _validate_reel_and_track(reel, track, line_no)

                op_tok = tokens[3]
                if op_tok == "C":
                    if len(tokens) != 8:
                        raise BundleError.malformed_exchange(
                            line_no, "cut event must have exactly 8 tokens"
                        )
                    edit_type = EdlEditType.cut()
                    trans_frames = 0
                    tc_start = 4
                elif op_tok == "D":
                    if len(tokens) != 9:
                        raise BundleError.malformed_exchange(
                            line_no,
                            "dissolve event requires transition frame count",
                        )
                    edit_type = EdlEditType.dissolve()
                    trans_frames = _parse_transition_dur(tokens[4], line_no)
                    tc_start = 5
                elif op_tok == "K":
                    edit_type = EdlEditType.key()
                    if len(tokens) == 9:
                        trans_frames = _parse_transition_dur(tokens[4], line_no)
                        tc_start = 5
                    else:
                        trans_frames = 0
                        tc_start = 4
                elif op_tok.startswith("W") and len(op_tok) == 4:
                    if len(tokens) != 9:
                        raise BundleError.malformed_exchange(
                            line_no,
                            "wipe event requires transition frame count",
                        )
                    wipe_code = _parse_ascii_uint(
                        op_tok[1:], 3, line_no, "invalid wipe code"
                    )
                    edit_type = EdlEditType.wipe(wipe_code)
                    trans_frames = _parse_transition_dur(tokens[4], line_no)
                    tc_start = 5
                else:
                    raise BundleError.malformed_exchange(
                        line_no, "unsupported CMX 3600 edit type"
                    )

                src_in = Timecode.parse(
                    tokens[tc_start], frame_rate, drop_frame, line_no
                )
                src_out = Timecode.parse(
                    tokens[tc_start + 1], frame_rate, drop_frame, line_no
                )
                rec_in = Timecode.parse(
                    tokens[tc_start + 2], frame_rate, drop_frame, line_no
                )
                rec_out = Timecode.parse(
                    tokens[tc_start + 3], frame_rate, drop_frame, line_no
                )
                if (
                    src_out.to_frame_count(frame_rate, drop_frame)
                    < src_in.to_frame_count(frame_rate, drop_frame)
                    or rec_out.to_frame_count(frame_rate, drop_frame)
                    < rec_in.to_frame_count(frame_rate, drop_frame)
                ):
                    raise BundleError.malformed_exchange(
                        line_no,
                        "out-point timecode precedes in-point timecode",
                    )
                b.charge_alloc(128)
                saw_event = True
                events.append(
                    EdlEvent(
                        event_num=event_num,
                        reel=reel,
                        track=track,
                        edit_type=edit_type,
                        transition_frames=trans_frames,
                        src_in=src_in,
                        src_out=src_out,
                        rec_in=rec_in,
                        rec_out=rec_out,
                    )
                )

        if nl < 0:
            break
        pos = nl + 1

    return EdlDocument(
        title=title,
        frame_rate=frame_rate,
        drop_frame=drop_frame,
        events=tuple(events),
    )


def _append_checked_line(
    parts: list[str],
    total_bytes: int,
    line: str,
    max_bytes: int,
    limit_name: str,
    budget: WorkBudget,
) -> int:
    line_bytes = len(line.encode("utf-8"))
    next_len = total_bytes + line_bytes
    if next_len > max_bytes:
        raise BundleError.limit_exceeded(limit_name, next_len, max_bytes)
    budget.charge_alloc(line_bytes)
    parts.append(line)
    return next_len


def format_cmx3600_edl(
    doc: EdlDocument, budget: WorkBudget | None = None
) -> str:
    """Format a validated :class:`EdlDocument` into canonical CMX 3600 EDL text."""
    b = resolve_work_budget(budget)
    b.charge(1)
    if not isinstance(doc, EdlDocument):
        raise BundleError.invalid_input(
            "doc", f"expected EdlDocument, got {type(doc).__name__}"
        )
    if doc.drop_frame and not doc.frame_rate.supports_drop_frame():
        raise BundleError.invalid_input(
            "drop_frame", "drop-frame EDL requires 29.97 fps"
        )
    if len(doc.events) > MAX_EDL_EVENTS:
        raise BundleError.limit_exceeded(
            "MAX_EDL_EVENTS", len(doc.events), MAX_EDL_EVENTS
        )
    _validate_edl_text_field(doc.title, 256, 1, "invalid EDL title")

    parts: list[str] = []
    total_bytes = 0
    total_bytes = _append_checked_line(
        parts,
        total_bytes,
        f"TITLE: {doc.title}\n",
        MAX_EDL_BYTES,
        "MAX_EDL_BYTES",
        b,
    )
    fcm = "DROP FRAME" if doc.drop_frame else "NON-DROP FRAME"
    total_bytes = _append_checked_line(
        parts,
        total_bytes,
        f"FCM: {fcm}\n",
        MAX_EDL_BYTES,
        "MAX_EDL_BYTES",
        b,
    )

    prev_num = 0
    for idx, ev in enumerate(doc.events):
        b.charge(1)
        line_no = idx + 1
        _validate_edl_event_for_doc(
            ev, prev_num, doc.frame_rate, doc.drop_frame, line_no
        )
        prev_num = ev.event_num
        if ev.edit_type.kind == "Cut":
            edit_str = "C"
        elif ev.edit_type.kind == "Dissolve":
            edit_str = f"D    {ev.transition_frames:03d}"
        elif ev.edit_type.kind == "Wipe":
            assert ev.edit_type.wipe_code is not None
            edit_str = f"W{ev.edit_type.wipe_code:03d} {ev.transition_frames:03d}"
        else:
            edit_str = (
                f"K    {ev.transition_frames:03d}"
                if ev.transition_frames > 0
                else "K"
            )
        line_body = (
            f"{ev.event_num:03d}  {ev.reel:<8s} {ev.track:<4s} {edit_str} "
            f"{ev.src_in.format_canonical(doc.drop_frame)} "
            f"{ev.src_out.format_canonical(doc.drop_frame)} "
            f"{ev.rec_in.format_canonical(doc.drop_frame)} "
            f"{ev.rec_out.format_canonical(doc.drop_frame)}"
        )
        body_bytes = len(line_body.encode("utf-8"))
        if body_bytes > MAX_EDL_LINE_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_EDL_LINE_BYTES", body_bytes, MAX_EDL_LINE_BYTES
            )
        total_bytes = _append_checked_line(
            parts,
            total_bytes,
            f"{line_body}\n",
            MAX_EDL_BYTES,
            "MAX_EDL_BYTES",
            b,
        )
        if ev.clip_name is not None:
            _validate_edl_text_field(
                ev.clip_name, 256, line_no, "invalid clip_name"
            )
            total_bytes = _append_checked_line(
                parts,
                total_bytes,
                f"* FROM CLIP NAME: {ev.clip_name}\n",
                MAX_EDL_BYTES,
                "MAX_EDL_BYTES",
                b,
            )
        if ev.comment is not None:
            _validate_edl_text_field(
                ev.comment, 256, line_no, "invalid comment"
            )
            total_bytes = _append_checked_line(
                parts,
                total_bytes,
                f"* COMMENT: {ev.comment}\n",
                MAX_EDL_BYTES,
                "MAX_EDL_BYTES",
                b,
            )

    return "".join(parts)


def _ftz_non_neg_sec(val: float) -> float:
    if val == 0.0 or abs(val) < SUBNORMAL_THRESHOLD:
        return 0.0
    return val


def _validate_label_fields(
    start_sec: object, end_sec: object, text: object, line: int
) -> tuple[float, float, str]:
    for name, raw in (("start_sec", start_sec), ("end_sec", end_sec)):
        if isinstance(raw, bool) or not isinstance(raw, int | float):
            raise BundleError.malformed_exchange(
                line,
                f"label {name} must be a finite float, got {type(raw).__name__}",
            )
    try:
        s = float(start_sec)  # type: ignore[arg-type]
        e = float(end_sec)  # type: ignore[arg-type]
    except OverflowError as exc:
        raise BundleError.malformed_exchange(
            line, "label timestamp overflows float"
        ) from exc
    if (
        not math.isfinite(s)
        or not math.isfinite(e)
        or s < 0.0
        or e < s
        or e > MAX_LABEL_TIME_SEC
    ):
        raise BundleError.malformed_exchange(
            line,
            (
                "label timestamps must be finite, non-negative, "
                "<= MAX_LABEL_TIME_SEC, and end >= start"
            ),
        )
    if not isinstance(text, str):
        raise BundleError.malformed_exchange(
            line, f"label text must be str, got {type(text).__name__}"
        )
    if len(text) > MAX_LABEL_TEXT_BYTES:
        raise BundleError.limit_exceeded(
            "MAX_LABEL_TEXT_BYTES", len(text), MAX_LABEL_TEXT_BYTES
        )
    try:
        encoded = text.encode("utf-8")
    except UnicodeEncodeError as exc:
        raise BundleError.malformed_exchange(
            line, "invalid UTF-8 in label text"
        ) from exc
    if len(encoded) > MAX_LABEL_TEXT_BYTES:
        raise BundleError.limit_exceeded(
            "MAX_LABEL_TEXT_BYTES", len(encoded), MAX_LABEL_TEXT_BYTES
        )
    if any(c == "\t" or is_forbidden_control_or_bidi(c) for c in text):
        raise BundleError.malformed_exchange(
            line,
            (
                "label text must not contain tabs, control, or "
                "Unicode BIDI/format characters"
            ),
        )
    return _ftz_non_neg_sec(s), _ftz_non_neg_sec(e), text


@dataclass(frozen=True, slots=True)
class AudacityLabel:
    """One validated Audacity Label Track entry (``start_sec\\tend_sec\\tlabel``)."""

    start_sec: float
    end_sec: float
    text: str

    def __post_init__(self) -> None:
        s, e, txt = _validate_label_fields(
            self.start_sec, self.end_sec, self.text, 1
        )
        object.__setattr__(self, "start_sec", s)
        object.__setattr__(self, "end_sec", e)
        object.__setattr__(self, "text", txt)

    @classmethod
    def create(
        cls, start_sec: float, end_sec: float, text: str
    ) -> AudacityLabel:
        """Validate and construct an :class:`AudacityLabel`."""
        return cls(start_sec=start_sec, end_sec=end_sec, text=text)


def _parse_label_time(s: str, line: int) -> float:
    if (
        not s
        or s.startswith("-")
        or s.startswith("+")
        or len(s) > 340
        or "_" in s
        or s.strip() != s
    ):
        raise BundleError.malformed_exchange(
            line, "invalid label timestamp token"
        )
    try:
        val = float(s)
    except ValueError as exc:
        raise BundleError.malformed_exchange(
            line, "failed to parse label timestamp"
        ) from exc
    if not math.isfinite(val) or val < 0.0 or val > MAX_LABEL_TIME_SEC:
        raise BundleError.malformed_exchange(
            line, "label timestamp non-finite or out of range"
        )
    return _ftz_non_neg_sec(val)


def parse_audacity_labels(
    text: str, budget: WorkBudget | None = None
) -> list[AudacityLabel]:
    """Parse an Audacity Label Track (``.txt``) via incremental line scanning."""
    b = resolve_work_budget(budget)
    b.charge(1)
    encoded = validate_str_utf8_bounded(
        "labels", text, MAX_LABEL_BYTES, "MAX_LABEL_BYTES"
    )
    scan_work = max(1, (len(encoded) + 15) // 16)
    b.charge(scan_work)

    if not text:
        return []

    labels: list[AudacityLabel] = []
    prev_start = 0.0
    pos = 0
    n = len(text)
    line_no = 0
    while pos < n:
        b.charge(1)
        nl = text.find("\n", pos)
        line_end = n if nl < 0 else nl
        line_no += 1
        raw_line = text[pos:line_end]
        line = raw_line[:-1] if raw_line.endswith("\r") else raw_line
        if not line:
            raise BundleError.malformed_exchange(
                line_no, "blank line in Audacity label track"
            )
        if len(labels) >= MAX_LABELS:
            raise BundleError.limit_exceeded(
                "MAX_LABELS", len(labels) + 1, MAX_LABELS
            )
        t1 = line.find("\t")
        if t1 < 0:
            raise BundleError.malformed_exchange(
                line_no, "missing end timestamp"
            )
        t2 = line.find("\t", t1 + 1)
        if t2 < 0:
            raise BundleError.malformed_exchange(line_no, "missing label text")
        if line.find("\t", t2 + 1) >= 0:
            raise BundleError.malformed_exchange(
                line_no, "unexpected extra tab-separated field in label line"
            )

        start_s = line[:t1]
        end_s = line[t1 + 1 : t2]
        label_s = line[t2 + 1 :]
        start_sec = _parse_label_time(start_s, line_no)
        end_sec = _parse_label_time(end_s, line_no)
        s_clean, e_clean, txt_clean = _validate_label_fields(
            start_sec, end_sec, label_s, line_no
        )
        if s_clean < prev_start:
            raise BundleError.malformed_exchange(
                line_no, "label start_sec must be non-decreasing"
            )
        prev_start = s_clean
        b.charge_alloc(32 + len(txt_clean.encode("utf-8")))
        labels.append(AudacityLabel(s_clean, e_clean, txt_clean))

        if nl < 0:
            break
        pos = nl + 1

    return labels


def format_audacity_labels(
    labels: Sequence[AudacityLabel], budget: WorkBudget | None = None
) -> str:
    """Format Audacity labels into canonical ``start_sec\\tend_sec\\tlabel\\n`` text."""
    b = resolve_work_budget(budget)
    b.charge(1)
    seq = validate_sequence_bounds(labels, "MAX_LABELS", MAX_LABELS)
    parts: list[str] = []
    total_bytes = 0
    prev_start = 0.0
    for idx, lbl in enumerate(seq):
        b.charge(1)
        line_no = idx + 1
        if not isinstance(lbl, AudacityLabel):
            raise BundleError.invalid_input(
                f"labels[{idx}]",
                f"expected AudacityLabel, got {type(lbl).__name__}",
            )
        s_clean, e_clean, txt_clean = _validate_label_fields(
            lbl.start_sec, lbl.end_sec, lbl.text, line_no
        )
        if s_clean < prev_start:
            raise BundleError.malformed_exchange(
                line_no, "label start_sec must be non-decreasing"
            )
        prev_start = s_clean
        line = f"{s_clean}\t{e_clean}\t{txt_clean}\n"
        total_bytes = _append_checked_line(
            parts, total_bytes, line, MAX_LABEL_BYTES, "MAX_LABEL_BYTES", b
        )
    return "".join(parts)
