# Strict outer trace framing

`ver35_trace.frame_native_trace(data, argv=...)` consumes immutable trace bytes
and the trusted launch context for the fixed native pilot diagnostic. It opens
no file, runs no process and interprets no candidate marker as authority.

The closed single-subject profile requires one consistent numeric PID, the
expected successful first exec with empty environment, complete quoted/balanced
syscall records and a matching exit_group/normal terminal pair. Every record
must be admitted; malformed, truncated, unsupported or extra records refuse.
Signals, unfinished/resumed records, extra exec and process creation are outside
this profile. Bounds cover total bytes, lines, records, nesting and strings.

```python
from ver35_trace import frame_native_trace

framed = frame_native_trace(raw_trace_bytes, argv=trusted_launch_argv)
# Retain framed.sha256/length, calls, counts and exit_status as structural data.
```

Argument strings, comments and numeric/errno returns remain opaque data. The
closed poll/ppoll timeout annotation is recognized. Unknown syscall names may
be retained structurally; they are never assumed allowed or pure. This is
framing of the strace representation, not a complete ABI/value decoder. Expected
argv must come from trusted launcher context, not the trace's own description.

The outer launcher now uses verbose structure decoding and a 4096-byte string
cap. Exceeding the cap produces an abbreviation the reader refuses. Raw capture
still has hard spool/output bounds. The earlier abbreviated diagnostic is
refused; the known pilot's new verbose trace is structurally admitted. The
fixed-tool selftest's narrow recognizers remain diagnostics.

Framing success grants no runtime/capability/approval verdict. Add strict
syscall/value semantics, approved startup/runtime attribution, declared/static/
observed checks, authenticated runtime and installed source/artifact/evidence/
policy/owner binding before qualification. Multi-process support remains
unsupported; F13 is unavailable. A nonzero exit can be structurally recorded
without becoming successful behavioral evidence.

```bash
python3 -m unittest discover -s code/scripts/tests -p test_ver35_trace.py
```

Tests use harmless text fixtures, preserving quoted candidate output as data
and refusing incomplete or unsupported lifecycle/record shapes. See
[VER35m](../specs/VER35m-strict-outer-trace-framing.md) and #21207.
