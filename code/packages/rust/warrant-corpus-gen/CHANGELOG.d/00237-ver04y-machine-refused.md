# Refuse `profile machine` documents as a whole (VER04y slice 2)

No emitted byte changes. `refuse_hardware` already refuses through `refuse_in_lane`, which now
covers `profile machine`; the sentence names the `machine` profile and lane `corpus-v2`. The
command line's own re-labelling of the ordinary parser's refusal reads the refused profile from
the error (`ParserError::refused_profile`). `lower.rs` ignores the two new `Declaration`
variants (unreachable past the gate). Test: `tests/machine_refused.rs`.
