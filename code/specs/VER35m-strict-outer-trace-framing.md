# VER35m — Strict single-subject outer trace framing

**Work item:** [#21207](https://github.com/adhithyan15/coding-adventures/issues/21207).
**Parent:** VER35l, #21189. This is structural admission, not a capability verdict.

The existing VER08b post-arm classifier is not a strict whole-lifecycle grammar.
Do not treat dropped unknown lines or candidate-origin ARMED markers as proof of
complete startup/operation coverage. Add a pure immutable-bytes reader for a
closed single-subject profile; unsupported shapes fail rather than disappear.

Bound trace bytes to 1 MiB, each line to 32 KiB, records to 20,000, argument
nesting to 32 and each syscall/result string to its enclosing line. Require
printable ASCII plus newline, a final newline, no empty/diagnostic lines and
one canonical positive numeric PID (at most 31 bits) on every record. Start with
one successful execve matching the trusted fixed pilot path/argv/nonce and
empty environment, then complete balanced syscall records, one exit_group and
its matching normal terminal exit, with no intervening/later records after
exit_group. No other exec/process creation, signal, unfinished/resumed,
interleaved PID or unsupported terminal record is admitted in this profile.

Parse quoted C strings/escapes, balanced parentheses/brackets/braces, comments
and top-level call/result separation without confusing quoted candidate output
with trace framing. Refuse unmatched delimiters, invalid escapes, unclosed
strings/comments, unknown suffixes and ellipsis outside quoted strings/comments.
Admit complete bounded numeric/hex returns, errno returns with a closed message
and the exit_group unknown return `?` only where defined. Preserve raw argument
and return text as data; this is not semantic decoding of every syscall value.
Admit only the observed closed `0 (Timeout)` annotation for poll/ppoll; other
return annotations are unsupported until independently specified and tested.
Unknown syscall names may be structurally recorded, never assumed pure/allowed.
Candidate ARMED/TAP/string content has no phase/policy meaning to this reader.

The outer tracer must request verbose unabridged structures and a reviewed
string cap (`-v -s 4096`), retaining existing hard spool/transport bounds. A
string longer than that cap produces truncation and is refused, never silently
accepted as complete. The earlier abbreviated diagnostic remains raw evidence
and must fail strict framing; regenerate the known pilot capture for a positive
diagnostic. This does not widen subject authority or make the old fixed-tool
regex recognizers qualification parsers.

Return exact raw trace SHA-256/length, PID, immutable syscall records/counts and
normal exit status under a versioned structural profile. Expected fixed argv
comes from trusted launcher context, not self-description in the trace. No file
or process access in the reader. A framing match does not establish runtime
provenance, memory-only effects, safe startup syscalls, declaration/static/
observed correspondence, multi-process completeness, installed source/artifact/
evidence/policy binding or owner approval. F13 stays unavailable.

Tests use harmless text fixtures and locally retained trusted diagnostic bytes:
valid quoting/nesting/comments/results, unknown syscall preservation, complete
launch/exit, bounded work and malformed/truncated/incomplete/unsupported shapes.
Do not execute an adversarial candidate or construct an exploit demonstration.
Independent security review before push; no registry/key/account operation.
