"""Strict single-subject trace framing, not syscall semantics or qualification.

Every record must be accounted for from expected exec through terminal exit.
Opaque argument values remain data: framing a syscall does not allow it. In
particular, candidate strings/ARMED markers never control a trusted phase.
Contract: VER35m-strict-outer-trace-framing.md.
"""

from __future__ import annotations

import hashlib
import json
import re
from collections import Counter
from dataclasses import dataclass

MAX_TRACE = 1024 * 1024
MAX_LINE = 32 * 1024
MAX_RECORDS = 20_000
MAX_DEPTH = 32
PROCESS_CALLS = {"execve", "execveat", "clone", "clone3", "fork", "vfork", "unshare", "setns"}
PAIR = {")": "(", "]": "[", "}": "{"}


class TraceError(Exception):
    """Fixed structural refusal with no input interpolation."""


@dataclass(frozen=True)
class Call:
    name: str
    arguments: str
    result: str


@dataclass(frozen=True)
class FramedTrace:
    sha256: str
    length: int
    pid: int
    calls: tuple[Call, ...]
    counts: tuple[tuple[str, int], ...]
    exit_status: int
    profile: str = "ver35-single-subject-strace-framing-v1"


def _quoted(text, start):
    """Scan bounded C-string spelling without interpreting its authority."""
    index = start + 1
    while index < len(text):
        char = text[index]
        if char == '"':
            return index + 1
        if char != "\\":
            index += 1
            continue
        index += 1
        if index >= len(text):
            break
        char = text[index]
        if char in '\\"abfnrtv':
            index += 1
        elif char in "01234567":
            end = index + 1
            while end < min(index + 3, len(text)) and text[end] in "01234567":
                end += 1
            if int(text[index:end], 8) > 255:
                raise TraceError("trace C-string byte escape is invalid")
            index = end
        elif char == "x" and re.fullmatch(r"[0-9a-fA-F]{2}", text[index + 1:index + 3]):
            index += 3
        else:
            raise TraceError("trace C-string escape is unsupported")
    raise TraceError("trace C-string is incomplete")


def _call(text):
    head = re.match(r"([a-z][a-z0-9_]{0,63})\(", text)
    if head is None:
        raise TraceError("unsupported trace record shape")
    start = head.end()
    stack, index = ["("], start
    while index < len(text):
        char = text[index]
        if char == '"':
            index = _quoted(text, index)
            continue
        if text.startswith("/*", index):
            end = text.find("*/", index + 2)
            if end < 0 or "/*" in text[index + 2:end]:
                raise TraceError("trace comment is incomplete or nested")
            index = end + 2
            continue
        if text.startswith("...", index) or char in "\\'" or text.startswith("*/", index):
            raise TraceError("trace arguments are truncated or unsupported")
        if char in "([{":
            stack.append(char)
            if len(stack) > MAX_DEPTH:
                raise TraceError("trace nesting exceeds limit")
        elif char in ")]}":
            if stack.pop() != PAIR[char]:
                raise TraceError("trace delimiters do not match")
            if not stack:
                suffix = re.fullmatch(r" += (.+)", text[index + 1:])
                if suffix is None:
                    raise TraceError("trace result framing is invalid")
                return Call(head[1], text[start:index], suffix[1])
        index += 1
    raise TraceError("trace syscall is incomplete")


def _result(call):
    result = call.result
    if result == "0 (Timeout)" and call.name in {"poll", "ppoll"}:
        return
    if result == "?":
        if call.name != "exit_group":
            raise TraceError("unknown trace result is unsupported")
        return
    if re.fullmatch(r"(?:0|[1-9][0-9]{0,19}|-[1-9][0-9]{0,18}|0x[0-9a-f]{1,16})", result):
        number = int(result, 16 if result.startswith("0x") else 10)
        if -(1 << 63) <= number < 1 << 64:
            return
    if re.fullmatch(r"-1 E[A-Z0-9_]{1,31} \([^()]{1,128}\)", result):
        return
    raise TraceError("unsupported or incomplete trace result")


def _expected_exec(argv):
    if (type(argv) not in (list, tuple) or len(argv) != 5 or any(type(arg) is not str for arg in argv)
            or argv[0] != "/subject/codec-validator" or argv[1] != "--rcg-child"
            or type(argv[2]) is not str or not re.fullmatch(r"ver35-native-[0-9a-f]{32}", argv[2])
            or argv[3] != "enforce" or argv[4] != "--rcg-container"):
        raise TraceError("unsupported trusted trace launch context")
    prefix = json.dumps(argv[0]) + ", [" + ", ".join(json.dumps(arg) for arg in argv) + "], "
    return re.compile(re.escape(prefix) + r"(?:\[\]|0x[0-9a-f]{1,16} /\* 0 vars \*/)")


def frame_native_trace(data, *, argv):
    """Admit structural coverage only; perform no file/process operations."""
    expected = _expected_exec(argv)
    if (type(data) is not bytes or not data or len(data) > MAX_TRACE or not data.endswith(b"\n")
            or data.count(b"\n") > MAX_RECORDS or any(byte != 10 and not 32 <= byte <= 126 for byte in data)):
        raise TraceError("trace bytes are incomplete, unsupported or oversized")
    pid, ending, status, calls = None, False, None, []
    for raw in data.split(b"\n")[:-1]:
        if len(raw) > MAX_LINE:
            raise TraceError("trace record exceeds limit")
        match = re.fullmatch(r"([1-9][0-9]{0,9}) +(.+)", raw.decode("ascii"))
        if match is None or int(match[1]) >= 1 << 31 or ending:
            raise TraceError("trace pid or lifecycle framing is invalid")
        actual_pid, text = int(match[1]), match[2]
        if pid is None:
            pid = actual_pid
        if actual_pid != pid:
            raise TraceError("multi-subject trace profile is unsupported")
        if status is not None:
            if text != f"+++ exited with {status} +++":
                raise TraceError("trace terminal record differs or is incomplete")
            ending = True
            continue
        call = _call(text)
        _result(call)
        if not calls:
            if call.name != "execve" or call.result != "0" or expected.fullmatch(call.arguments) is None:
                raise TraceError("trace launch differs from trusted context")
        elif call.name in PROCESS_CALLS:
            raise TraceError("additional process or execution is unsupported")
        if call.name == "exit_group":
            if call.result != "?" or re.fullmatch(r"0|[1-9][0-9]{0,2}", call.arguments) is None or int(call.arguments) > 255:
                raise TraceError("trace exit-group record is unsupported")
            status = int(call.arguments)
        calls.append(call)
    if not ending:
        raise TraceError("trace lifecycle is incomplete")
    return FramedTrace(hashlib.sha256(data).hexdigest(), len(data), pid, tuple(calls),
                       tuple(sorted(Counter(call.name for call in calls).items())), status)
