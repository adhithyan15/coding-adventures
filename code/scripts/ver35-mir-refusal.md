# Fixed structured MIR refusal data

`ver35_mir_refusal.require_mir_type_error(payload)` is a host-free data predicate
over the existing bounded pinned rustc JSON diagnostic format. It expects one
top-level E0308 error and exactly one direct unexpanded primary span wholly
inside the independently fixed string-literal byte region of the original
type-error fixture. The expected source file role is fixed. Neither source,
file, code, region, policy nor host backend can be overridden by the caller.

An optional single pinned abort summary is the only other allowed error root.
All diagnostic fields/children/spans retain independent decoder schema/type/
budget validation. Rendered/source/error-message strings and child-only codes
cannot supply the required root or primary witness; wrong/expanded/multiple
primary spans and unrelated/ambiguous errors refuse.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_mir_refusal.py

The result freezes the fixed case/code/span and source/stderr identities. Its
description remains data-only, unauthenticated/source-unbound and capability/
eligibility-not-evaluated. Fabricated JSON can satisfy the finite predicate;
that proves no actual compiler execution, semantic honesty or authorization.
No original message/source payload or producer path enters refusal metadata.

This prerequisite changes no native program, mode, session or old control.
Later assembly must stage the same retained fixture bytes in a closed JSON
native context and independently own actual source/ELF/tools/runtime/exit/
output/cleanup. Earlier rendered-text controls retain their weaker status.
No CLI, parser execution, registry/key/account or F13 operation occurs here.

See [VER35bv](../specs/VER35bv-fixed-mir-structured-refusal.md) and #21304.
