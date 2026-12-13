"""KILN09's fixture-only decision over complete immutable compiler inputs.

A public declaration is a smaller object than a compiler interface. Go can
consume inline and generic bodies, escape information, layout and ABI details.
This experiment therefore compares the *whole* compiler archive and the whole
declared consumer context. It never projects signatures or trusts a short
fingerprint. Different implementation/linker bytes belong to linking, which the
fixture's explicitly injected runner must perform for every case.

This module only admits and compares values. It imports no native adapter,
initializes no store, and obtains no host service. Its bounded snapshots are
not a sandbox or a certificate of complete/hermetic compiler reads. The native
fixture and its mandatory link/execution observations qualify that experiment;
this decision authorizes no production dependency cutoff or skipped test.
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass

_MIB = 1 << 20
_ARTIFACT_LIMIT = 64 * _MIB


class CompileContextError(ValueError):
    """A bounded field/category diagnostic without source or environment data."""

    def __init__(self, field: str, kind: str) -> None:
        self.field, self.kind = field, kind
        super().__init__(f"compiler context rejected: {field}: {kind}")


def _text(value, field, limit, *, empty=False, no_nul=False):
    if type(value) is not str:
        raise CompileContextError(field, "text_type")
    # A UTF-8 representation cannot be shorter than its codepoint count. Refuse
    # oversized strings before allocating an encoded copy, then check the exact
    # byte budget (multibyte text can exceed it) and invalid surrogate encodings.
    if (not value and not empty) or len(value) > limit:
        raise CompileContextError(field, "text_bound")
    if no_nul and "\0" in value:
        raise CompileContextError(field, "nul")
    try:
        size = len(value.encode("utf-8"))
    except UnicodeError as error:
        raise CompileContextError(field, "utf8") from error
    if size > limit:
        raise CompileContextError(field, "text_bound")
    return size


def _blob(value, field, limit, *, nonempty=False):
    if type(value) is not bytes:
        raise CompileContextError(field, "bytes_type")
    if len(value) > limit or (nonempty and not value):
        raise CompileContextError(field, "bytes_bound")
    return value


def _bounded(values, field, count):
    """Inspect at most count+1 elements without retaining the excess element."""
    if isinstance(values, (str, bytes, bytearray, set, frozenset, Mapping)):
        raise CompileContextError(field, "collection_type")
    rows = []
    try:
        for row in values:
            if len(rows) >= count:
                raise CompileContextError(field, "count_bound")
            rows.append(row)
    except CompileContextError:
        raise
    except Exception as error:
        raise CompileContextError(field, "collection_type") from error
    return tuple(rows)


def _pairs(values, field, count):
    if isinstance(values, Mapping):
        try:
            values = values.items()
        except Exception as error:
            raise CompileContextError(field, "collection_type") from error
    rows = _bounded(values, field, count)
    for row in rows:
        if type(row) not in (tuple, list) or len(row) != 2:
            raise CompileContextError(field, "pair_type")
    return rows


def _byte_map(values, field, count, per_item, aggregate):
    result, names, total = [], set(), 0
    for name, data in _pairs(values, field, count):
        _text(name, field, 1024)
        if name in names:
            raise CompileContextError(field, "duplicate")
        _blob(data, field, per_item)
        total += len(data)
        if total > aggregate:
            raise CompileContextError(field, "aggregate_bound")
        names.add(name)
        result.append((name, data))
    return tuple(sorted(result))


def _environment(values):
    result, names, total = [], set(), 0
    for name, value in _pairs(values, "environment", 64):
        total += _text(name, "environment", 128, no_nul=True)
        total += _text(value, "environment", 4096, empty=True, no_nul=True)
        if name in names:
            raise CompileContextError("environment", "duplicate")
        if total > 64 << 10:
            raise CompileContextError("environment", "aggregate_bound")
        names.add(name)
        result.append((name, value))
    return tuple(sorted(result))


@dataclass(frozen=True, slots=True)
class CompileContext:
    """A validated snapshot; named input order is irrelevant, argv order matters.

    The constructor accepts mappings or bounded name/value pair sequences for
    named inputs, and sequences for argv/target. It retains exact immutable byte
    buffers by reference, but snapshots every containing collection. Fields hold
    canonical tuples after construction; no caller-owned mutable view remains.
    """

    compiler: bytes
    argv: tuple[str, ...]
    package: str
    target: tuple[str, str, str]
    environment: tuple[tuple[str, str], ...]
    sources: tuple[tuple[str, bytes], ...]
    importcfg: bytes
    archives: tuple[tuple[str, bytes], ...]

    def __post_init__(self):
        _blob(self.compiler, "compiler", _ARTIFACT_LIMIT, nonempty=True)
        argv = _bounded(self.argv, "argv", 256)
        total = 0
        for argument in argv:
            total += _text(argument, "argv", 4096, no_nul=True)
            if total > 64 << 10:
                raise CompileContextError("argv", "aggregate_bound")
        _text(self.package, "package", 1024)
        target = _bounded(self.target, "target", 3)
        if len(target) != 3:
            raise CompileContextError("target", "shape")
        for value in target:
            _text(value, "target", 64)
        environment = _environment(self.environment)
        sources = _byte_map(self.sources, "sources", 16, 64 << 10, 256 << 10)
        _blob(self.importcfg, "importcfg", _MIB)
        archives = _byte_map(self.archives, "archives", 256, _ARTIFACT_LIMIT, 256 * _MIB)
        for field, value in (("argv", argv), ("target", target),
                             ("environment", environment), ("sources", sources),
                             ("archives", archives)):
            object.__setattr__(self, field, value)


def _context(value, field):
    if type(value) is not CompileContext:
        raise CompileContextError(field, "context_type")
    # Frozen Python values are not an adversarial-code boundary. Re-admission
    # nevertheless refuses a bypassed constructor or a mutable/noncanonical
    # field installed by reflective code, without trusting type annotations.
    try:
        snapshot = CompileContext(value.compiler, value.argv, value.package,
                                  value.target, value.environment, value.sources,
                                  value.importcfg, value.archives)
    except CompileContextError:
        raise
    except Exception as error:
        raise CompileContextError(field, "context_type") from error
    if snapshot != value:
        raise CompileContextError(field, "noncanonical")


def can_reuse(previous_context, next_context,
              previous_provider_compiler, next_provider_compiler) -> bool:
    """True only for complete equal contexts and equal full compiler archives.

    Both sides are admitted before deciding, even if an earlier difference could
    already imply False. Invalid inputs are failures, never a cache decision.
    Provider compilation, fresh implementation linking and execution remain the
    fixture runner's mandatory work regardless of this return value.
    """
    _context(previous_context, "previous_context")
    _context(next_context, "next_context")
    _blob(previous_provider_compiler, "previous_provider_compiler", _ARTIFACT_LIMIT, nonempty=True)
    _blob(next_provider_compiler, "next_provider_compiler", _ARTIFACT_LIMIT, nonempty=True)
    return (previous_context == next_context
            and previous_provider_compiler == next_provider_compiler)
