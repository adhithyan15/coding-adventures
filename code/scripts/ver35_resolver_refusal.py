"""Use/module direct-primary witnesses remain unauthenticated fixed data.

The native modes already emit JSON, but their older code-only transports do
not prove where an error arose. Select each immutable fixed source/file here;
never import host probes or accept caller policy. The later owning application
must establish actual staging, exit, streams, producer and runtime context.
VER35cd changes no native source or historical diagnostic profile.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass

from ver35_fixture_refusal import FixtureTypeRefusal, SourceIdentity
from ver35_rust_diagnostics import DiagnosticError, decode_diagnostics

_USE_PREFIX = (b"#![no_std]\n#![allow(unused_imports, dead_code, non_upper_case_globals)]\n"
               b"use core::fmt as presentation;\n"
               b"mod local { pub struct Pair(pub u32); pub const MAGIC:u32=7; pub fn value()->u32 {7} }\n"
               b"use local::Pair as Both;\nuse local::{MAGIC as magic, value as value_alias};\n"
               b"use local::*;\nuse core::stringify as build_name;\n"
               b"pub fn sample()->u32 {value_alias()+magic}\n")
_MISMATCH = b'pub fn mismatch()->u32 {"deliberate mismatch"}\n'
USE_ROOT = _USE_PREFIX + _MISMATCH
MODULE_ROOT = (b"#![allow(ambiguous_glob_reexports, non_ascii_idents, mixed_script_confusables)]\n"
               + _USE_PREFIX + b"pub use core::primitive::u8 as Byte;\n" + _MISMATCH)


class ResolverRefusalError(Exception):
    """Fixed refusal without source, diagnostic payload or caller input paths."""


def _context(case):
    if type(case) is not str:
        raise ResolverRefusalError("structured resolver context refused")
    if case == "use-type-error":
        return "/input/use-fixture.rs", USE_ROOT
    if case == "module-type-error":
        return "/input/module-fixture.rs", MODULE_ROOT
    raise ResolverRefusalError("structured resolver context refused")


@dataclass(frozen=True)
class ResolverTypeRefusal(FixtureTypeRefusal):
    """Reuse frozen data identities, with a distinct closed-profile schema."""

    def describe(self):
        return super().describe() | {"schema": "ver35-fixed-resolver-refusal-data-v1"}


def require_resolver_type_error(payload, *, case):
    file_name, source = _context(case)
    region = (source.index(b'"'), source.rindex(b'"')+1)
    try:
        records = decode_diagnostics(payload)
    except DiagnosticError:
        raise ResolverRefusalError("structured resolver diagnostic bytes refused") from None
    errors = tuple(row for row in records if row.level == "error")
    roots = tuple(row for row in errors if row.code == "E0308")
    if (len(roots) != 1 or sum(row.abort_summary for row in errors) > 1
            or any(row.code != "E0308" and not row.abort_summary for row in errors)):
        raise ResolverRefusalError("structured resolver primary error identities differ")
    primary = tuple(span for span in roots[0].spans if span.is_primary)
    if len(primary) != 1:
        raise ResolverRefusalError("structured resolver primary span count differs")
    span = primary[0]
    if span.expanded or span.file_name != file_name or not region[0] <= span.start < span.end <= region[1]:
        raise ResolverRefusalError("structured resolver direct source span differs")
    identity = SourceIdentity("root", len(source), hashlib.sha256(source).hexdigest())
    return ResolverTypeRefusal(case, span.start, span.end, (identity,), len(payload), hashlib.sha256(payload).hexdigest())
