"""Closed observed pure BPF profile, independent of candidate filter generation.

Input origin is a caller-trusted observer precondition. Matching installation
and post-install calls leaves startup, source coverage and eligibility open.
This module performs no host service operation. Contract: VER35t.
"""

from __future__ import annotations

import hashlib
import re
import struct
from collections import Counter

from ver35_trace import TraceError, _quoted, frame_native_trace

PROFILE = "ver35-observed-pure-seccomp-x86_64-v1"
KILL, ALLOW = 0x80000000, 0x7FFF0000

# An independently authored classic BPF listing. Each tuple is (code,jt,jf,k).
# LD.W.ABS reads one low32 word of seccomp_data. JMP offsets count instructions
# after the jump, not from it. RET terminates; no backward branch is possible.
#
# 0..3: architecture mismatch kills before nr is read. x32 syscall numbers
# retain their high bit, so none matches the six closed x86_64 numbers below.
# 4..9: write1 jumps over its block on mismatch; fd1/2 alone reach ALLOW.
# 10..14: mmap9 tests PROT_EXEC in arg2, routing a set bit to KILL.
# 15..18: munmap11 and brk12 are allocator-only baseline operations.
# 19..24: futex202 admits only WAKE1 and WAKE_PRIVATE129 in arg1.
# 25..27: exit_group231 is allowed; every other number reaches final KILL.
# The public decoder requires equality of every word, including every branch.
EXPECTED = (
    (0x20,0,0,4), (0x15,1,0,0xC000003E), (0x06,0,0,KILL), (0x20,0,0,0),
    (0x15,0,5,1), (0x20,0,0,16), (0x15,2,0,1), (0x15,1,0,2), (0x06,0,0,KILL), (0x06,0,0,ALLOW),
    (0x15,0,4,9), (0x20,0,0,32), (0x45,1,0,4), (0x06,0,0,ALLOW), (0x06,0,0,KILL),
    (0x15,0,1,11), (0x06,0,0,ALLOW), (0x15,0,1,12), (0x06,0,0,ALLOW),
    (0x15,0,5,202), (0x20,0,0,24), (0x15,2,0,1), (0x15,1,0,129), (0x06,0,0,KILL), (0x06,0,0,ALLOW),
    (0x15,0,1,231), (0x06,0,0,ALLOW), (0x06,0,0,KILL),
)
STMT = re.compile(r"BPF_STMT\((BPF_LD\|BPF_W\|BPF_ABS|BPF_RET\|BPF_K), ([^)]+)\)")
JUMP = re.compile(r"BPF_JUMP\(BPF_JMP\|BPF_K\|(BPF_JEQ|BPF_JSET), ([^,)]+), ([^,)]+), ([^,)]+)\)")


class SeccompError(Exception):
    """Fixed refusal without raw trace/payload interpolation."""


def _word(text, *, maximum=0xFFFFFFFF):
    if text in {"SECCOMP_RET_KILL_PROCESS","SECCOMP_RET_ALLOW"}:
        value = KILL if text == "SECCOMP_RET_KILL_PROCESS" else ALLOW
    elif re.fullmatch(r"0|[1-9][0-9]{0,9}|0x[0-9a-f]{1,8}",text):
        value = int(text,16 if text.startswith("0x") else 10)
    else:
        raise SeccompError("observed filter operand is unsupported")
    if value > maximum:
        raise SeccompError("observed filter operand exceeds limit")
    return value


def _program(arguments):
    head = re.fullmatch(r"SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_TSYNC, \{len=28, filter=\[(.*)\]\}",arguments)
    if head is None:
        raise SeccompError("observed filter installation shape is unsupported")
    text, position, words = head[1], 0, []
    while position < len(text) and len(words) < 28:
        statement = STMT.match(text,position)
        jump = JUMP.match(text,position)
        if statement:
            words.append((0x20 if statement[1] == "BPF_LD|BPF_W|BPF_ABS" else 0x06,0,0,_word(statement[2])))
            position = statement.end()
        elif jump:
            words.append((0x15 if jump[1] == "BPF_JEQ" else 0x45,_word(jump[3],maximum=255),
                          _word(jump[4],maximum=255),_word(jump[2])))
            position = jump.end()
        else:
            raise SeccompError("observed filter instruction is unsupported")
        if position == len(text):
            break
        if text[position:position+2] != ", " or position+2 == len(text):
            raise SeccompError("observed filter instruction framing is invalid")
        position += 2
    if position != len(text) or tuple(words) != EXPECTED:
        raise SeccompError("observed filter differs from the closed pure program")
    return b"".join(struct.pack("<HBBI",*word) for word in words)


def _arguments(text):
    # Framing already validated quotes/delimiters. Split top-level commas only;
    # quoted output may contain commas without introducing an extra argument.
    parts, depth, start, index = [], 0, 0, 0
    while index < len(text):
        char = text[index]
        if char == '"':
            index = _quoted(text,index)
            continue
        if char in "([{":
            depth += 1
        elif char in ")]}":
            depth -= 1
        elif char == "," and depth == 0:
            parts.append(text[start:index].strip())
            start = index+1
        index += 1
    return (*parts,text[start:].strip())


def _unsigned(text, *, positive=False):
    if not re.fullmatch(r"0|[1-9][0-9]{0,19}|0x[0-9a-f]{1,16}",text):
        return False
    value = int(text,16 if text.startswith("0x") else 10)
    return int(positive) <= value < 1 << 64


def _pointer(text):
    return text == "NULL" or re.fullmatch(r"0x[0-9a-f]{1,16}",text) is not None


def _post_call(call):
    args = _arguments(call.arguments)
    if call.name == "write" and len(args) == 3:
        data = args[1]
        readable = _pointer(data) or data.startswith('"') and _quoted(data,0) == len(data)
        return args[0] in {"1","2"} and readable and _unsigned(args[2])
    if call.name == "brk" and len(args) == 1:
        return _pointer(args[0])
    if call.name == "munmap" and len(args) == 2:
        return _pointer(args[0]) and _unsigned(args[1],positive=True)
    if call.name == "futex" and len(args) == 3:
        return _pointer(args[0]) and args[1] in {"FUTEX_WAKE","FUTEX_WAKE_PRIVATE","1","129"} and _unsigned(args[2])
    if call.name == "mmap" and len(args) == 6:
        protection = args[2].split("|")
        flags = args[3].split("|")
        return (_pointer(args[0]) and _unsigned(args[1],positive=True)
                and (protection == ["PROT_NONE"] or len(protection) == len(set(protection))
                     and set(protection) <= {"PROT_READ","PROT_WRITE"})
                and len(flags) == 2 and set(flags) == {"MAP_PRIVATE","MAP_ANONYMOUS"} and args[4:] == ("-1","0"))
    return call.name == "exit_group" and len(args) == 1 and args[0] == "0"


def inspect_pure_installation(data, *, argv):
    """Conditional observed installation/post-call agreement; startup stays open."""
    try:
        framed = frame_native_trace(data,argv=argv)
        installs = [i for i,call in enumerate(framed.calls) if call.name == "seccomp"]
        if len(installs) != 1 or framed.exit_status != 0:
            raise SeccompError("observed filter lifecycle is unsupported")
        index = installs[0]
        call = framed.calls[index]
        if call.result != "0" or any(c.name == "prctl" and c.arguments.startswith("PR_SET_SECCOMP") for c in framed.calls):
            raise SeccompError("observed filter installation failed or has alternatives")
        if not any(c.name == "prctl" and c.arguments == "PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0" and c.result == "0"
                   for c in framed.calls[:index]):
            raise SeccompError("observed no-new-privileges setup is missing")
        program = _program(call.arguments)
        after = framed.calls[index+1:]
        if any(not _post_call(call) for call in after):
            raise SeccompError("post-install syscall or arguments are outside the supported pure profile")
    except TraceError:
        raise SeccompError("observed trace framing is unsupported") from None
    return {"schema":PROFILE,"eligibility":"not-evaluated","capability_verdict":"not-evaluated",
            "input_origin":"caller-trusted-independent-observer-precondition",
            "trace":{"sha256":framed.sha256,"length":framed.length},
            "program":{"sha256":hashlib.sha256(program).hexdigest(),"length":len(program),"instruction_count":28},
            "installation_index":index,"startup_records":index,"startup_policy":"not-evaluated",
            "installation":"observed-expected-pure-program","post_install_counts":dict(sorted(Counter(c.name for c in after).items()))}
