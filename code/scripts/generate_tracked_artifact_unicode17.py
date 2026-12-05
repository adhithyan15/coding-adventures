#!/usr/bin/env python3
"""Generate the pinned Unicode 17 tracked-artifact policy substrate.

The generated modules are source-embedded so validation never reads Unicode
data from the filesystem and never inherits the host runtime's tables. This
generator is the only networked step: it downloads exact Unicode Consortium
files, verifies their SHA-256 digests, renders every runtime, and exercises the
official normalization and case-folding vectors before accepting output.
"""

from __future__ import annotations

import argparse
import ctypes
import hashlib
import importlib.util
import json
import os
import shutil
import signal
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

UNICODE_VERSION = "17.0.0"
UCD_BASE = f"https://www.unicode.org/Public/{UNICODE_VERSION}/ucd/"
LICENSE_URL = "https://www.unicode.org/license.txt"
LICENSE_SHA256 = "e7a93b009565cfce55919a381437ac4db883e9da2126fa28b91d12732bc53d96"
LICENSE_SIZE = 1995
LICENSE_PATH = Path("code/specs/fixtures/build-tool-v1/UNICODE-LICENSE.txt")
LICENSE_TARGETS = (
    Path("code/programs/python/build-tool/UNICODE-LICENSE.txt"),
    Path("code/programs/dotnet/build-tool-csharp/UNICODE-LICENSE.txt"),
    Path("code/programs/dotnet/build-tool-fsharp/UNICODE-LICENSE.txt"),
    Path("code/programs/typescript/build-tool/UNICODE-LICENSE.txt"),
    Path("code/programs/ruby/build-tool/UNICODE-LICENSE.txt"),
    Path("code/programs/elixir/build-tool/UNICODE-LICENSE.txt"),
    Path("code/programs/lua/build-tool/UNICODE-LICENSE.txt"),
    Path("code/programs/perl/build-tool/UNICODE-LICENSE.txt"),
    Path("code/programs/haskell/build-tool/UNICODE-LICENSE.txt"),
    Path("code/programs/swift/build-tool/UNICODE-LICENSE.txt"),
    Path("code/programs/dart/build-tool/UNICODE-LICENSE.txt"),
)
SOURCES = {
    "UnicodeData.txt": "2e1efc1dcb59c575eedf5ccae60f95229f706ee6d031835247d843c11d96470c",
    "CompositionExclusions.txt": "2f239196ef3b5b61db5cc476e9bd80f534d15aa1b74e1be1dea5d042a344c85f",
    "CaseFolding.txt": "ff8d8fefbf123574205085d6714c36149eb946d717a0c585c27f0f4ef58c4183",
    "SpecialCasing.txt": "efc25faf19de21b92c1194c111c932e03d2a5eaf18194e33f1156e96de4c9588",
    "NormalizationTest.txt": "5019ffd530751a741900c849c0e010332f142a3612234639bd200b82138a87db",
}
SOURCE_SIZES = {
    "UnicodeData.txt": 2_198_209,
    "CompositionExclusions.txt": 9_007,
    "CaseFolding.txt": 87_539,
    "SpecialCasing.txt": 17_049,
    "NormalizationTest.txt": 2_827_429,
}

PYTHON_TARGETS = (
    Path("code/scripts/tracked_artifact_unicode17.py"),
    Path(
        "code/programs/python/build-tool/src/build_tool/tracked_artifact_unicode17.py"
    ),
)
CSHARP_TARGET = Path(
    "code/programs/dotnet/build-tool-csharp/TrackedArtifactUnicode17.g.cs"
)
TYPESCRIPT_TARGET = Path(
    "code/programs/typescript/build-tool/src/tracked-artifact-unicode17.ts"
)
RUBY_TARGET = Path(
    "code/programs/ruby/build-tool/lib/build_tool/tracked_artifact_unicode17.rb"
)
ELIXIR_TARGET = Path(
    "code/programs/elixir/build-tool/lib/build_tool/tracked_artifact_unicode17.ex"
)
LUA_TARGET = Path(
    "code/programs/lua/build-tool/lib/build_tool/tracked_artifact_unicode17.lua"
)
PERL_TARGET = Path(
    "code/programs/perl/build-tool/lib/CodingAdventures/BuildTool/"
    "TrackedArtifactUnicode17.pm"
)
HASKELL_TARGET = Path(
    "code/programs/haskell/build-tool/src/TrackedArtifactUnicode17.hs"
)
SWIFT_TARGET = Path(
    "code/programs/swift/build-tool/Sources/BuildToolCore/"
    "TrackedArtifactUnicode17.swift"
)
DART_TARGET = Path(
    "code/programs/dart/build-tool/lib/src/tracked_artifact_unicode17.dart"
)


class _RejectRedirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, file_pointer, code, message, headers, new_url):
        raise RuntimeError(f"Unicode download refused redirect from {request.full_url}")


_HTTPS_OPENER = urllib.request.build_opener(_RejectRedirects())

# Transient-failure retry for the pinned Unicode download.
#
# CI runners occasionally fail the TLS handshake to www.unicode.org ("The
# handshake operation timed out"), which used to fail a whole conformance job
# on infrastructure noise.  Only failures that say nothing about the bytes are
# retried:
#
#     retried    socket/TLS timeouts, refused or reset connections,
#                HTTP 429 and 5xx
#     never      a redirect (refused by _RejectRedirects), HTTP 4xx other than
#                429, a final-URL drift, and (in _download_exact) a size or
#                SHA-256 mismatch
#
# The integrity checks stay fail-closed: a retry can only ever hand back bytes
# that must still match the pinned size and digest exactly.
_DOWNLOAD_ATTEMPTS = 4
_DOWNLOAD_BACKOFF_SECONDS = (2.0, 4.0, 8.0)
_sleep = time.sleep  # indirection so tests do not wait


def _is_transient(error: BaseException) -> bool:
    if isinstance(error, urllib.error.HTTPError):
        return error.code == 429 or 500 <= error.code < 600
    # A certificate the client refuses is a security verdict (or an attack in
    # progress), not network noise: never retry it.
    if isinstance(error, ssl.CertificateError) or isinstance(
        getattr(error, "reason", None), ssl.CertificateError
    ):
        return False
    return isinstance(error, (urllib.error.URLError, TimeoutError, ConnectionError))


def _describe(error: BaseException) -> str:
    """Exception class plus a bounded, printable repr: server-supplied reason
    text never reaches the CI log raw (no control characters, no flooding)."""
    if isinstance(error, urllib.error.HTTPError):
        return f"HTTPError {error.code}"
    return f"{type(error).__name__}: {str(error)!r}"[:200]


def _fetch_with_retry(url: str, *, read_limit: int, label: str) -> bytes:
    for attempt in range(1, _DOWNLOAD_ATTEMPTS + 1):
        try:
            with _HTTPS_OPENER.open(url, timeout=30) as response:  # nosec B310
                if response.geturl() != url:
                    raise RuntimeError(f"Unicode source final URL drift for {label}")
                return response.read(read_limit)
        except Exception as error:  # classified by _is_transient just below
            if not _is_transient(error) or attempt == _DOWNLOAD_ATTEMPTS:
                raise
            if isinstance(error, urllib.error.HTTPError):
                error.close()  # release the error response before waiting
            delay = _DOWNLOAD_BACKOFF_SECONDS[attempt - 1]
            print(
                f"Unicode download of {label} failed transiently "
                f"(attempt {attempt}/{_DOWNLOAD_ATTEMPTS}): {_describe(error)}; "
                f"retrying in {delay:g}s",
                file=sys.stderr,
            )
            _sleep(delay)
    raise AssertionError("unreachable: the loop either returns or raises")


def _download_exact(
    url: str,
    *,
    expected_size: int,
    expected_hash: str,
    label: str,
) -> bytes:
    parsed = urllib.parse.urlsplit(url)
    if (
        parsed.scheme != "https"
        or parsed.hostname != "www.unicode.org"
        or parsed.port not in {None, 443}
        or parsed.username is not None
        or parsed.password is not None
    ):
        raise RuntimeError(f"Unicode source URL left the pinned HTTPS origin: {url}")
    payload = _fetch_with_retry(url, read_limit=expected_size + 1, label=label)
    if len(payload) != expected_size:
        raise RuntimeError(
            f"Unicode source size mismatch for {label}: "
            f"expected {expected_size}, received {len(payload)}"
        )
    actual_hash = hashlib.sha256(payload).hexdigest()
    if actual_hash != expected_hash:
        raise RuntimeError(
            f"Unicode source hash mismatch for {label}: "
            f"expected {expected_hash}, received {actual_hash}"
        )
    return payload


def _download_sources() -> dict[str, str]:
    sources: dict[str, str] = {}
    for name, expected_hash in SOURCES.items():
        payload = _download_exact(
            UCD_BASE + name,
            expected_size=SOURCE_SIZES[name],
            expected_hash=expected_hash,
            label=name,
        )
        sources[name] = payload.decode("utf-8")
    return sources


def _parse_sources(
    sources: dict[str, str],
) -> tuple[
    list[tuple[int, int]],
    list[tuple[int, bool, tuple[int, ...]]],
    list[tuple[int, int, int]],
    list[tuple[int, tuple[int, ...]]],
    list[tuple[int, tuple[int, ...]]],
]:
    exclusions = {
        int(line.split("#", 1)[0].strip(), 16)
        for line in sources["CompositionExclusions.txt"].splitlines()
        if line.split("#", 1)[0].strip()
    }
    combining: list[tuple[int, int]] = []
    decomposition: list[tuple[int, bool, tuple[int, ...]]] = []
    composition: list[tuple[int, int, int]] = []
    uppercase: dict[int, tuple[int, ...]] = {}

    for line in sources["UnicodeData.txt"].splitlines():
        fields = line.split(";")
        scalar = int(fields[0], 16)
        combining_class = int(fields[3])
        if combining_class:
            combining.append((scalar, combining_class))

        raw_decomposition = fields[5]
        if raw_decomposition:
            values = raw_decomposition.split()
            compatibility = values[0].startswith("<")
            if compatibility:
                values = values[1:]
            mapping = tuple(int(value, 16) for value in values)
            decomposition.append((scalar, compatibility, mapping))
            if not compatibility and len(mapping) == 2 and scalar not in exclusions:
                composition.append((mapping[0], mapping[1], scalar))

        if fields[12]:
            uppercase[scalar] = (int(fields[12], 16),)

    folding: dict[int, tuple[int, ...]] = {}
    for line in sources["CaseFolding.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload:
            continue
        fields = [field.strip() for field in payload.split(";")]
        scalar = int(fields[0], 16)
        status = fields[1]
        mapping = tuple(int(value, 16) for value in fields[2].split())
        if status in {"C", "F"}:
            folding[scalar] = mapping

    for line in sources["SpecialCasing.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload:
            continue
        fields = [field.strip() for field in payload.split(";")]
        if fields[4]:
            continue
        uppercase[int(fields[0], 16)] = tuple(
            int(value, 16) for value in fields[3].split()
        )

    return (
        sorted(combining),
        sorted(decomposition),
        sorted(composition),
        sorted(folding.items()),
        sorted(uppercase.items()),
    )


def _mapping_lines(rows: list[tuple[int, tuple[int, ...]]]) -> str:
    return "\n".join(
        f"{scalar:X};{','.join(f'{value:X}' for value in mapping)}"
        for scalar, mapping in rows
    )


def _render_python(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    combining, decomposition, composition, folding, uppercase = tables
    combining_text = "\n".join(f"{cp:X};{ccc}" for cp, ccc in combining)
    decomposition_text = "\n".join(
        f"{cp:X};{'K' if compat else 'C'};{','.join(f'{value:X}' for value in mapping)}"
        for cp, compat, mapping in decomposition
    )
    composition_text = "\n".join(
        f"{left:X},{right:X};{result:X}" for left, right, result in composition
    )
    folding_text = _mapping_lines(folding)
    uppercase_text = _mapping_lines(uppercase)
    source_hashes = "\n".join(
        f"# {name}: sha256:{digest}" for name, digest in SOURCES.items()
    )
    return f'''# ruff: noqa
"""Generated Unicode {UNICODE_VERSION} data and algorithms.

DO NOT EDIT. Run ``python code/scripts/generate_tracked_artifact_unicode17.py``.
Sources: {UCD_BASE}
{source_hashes}
Unicode data is used under Unicode License v3. Every source and binary
distribution carries the full notice as UNICODE-LICENSE.txt
(sha256:{LICENSE_SHA256}).
"""

from __future__ import annotations

UNICODE_VERSION = "{UNICODE_VERSION}"

_COMBINING_DATA = """{combining_text}"""
_DECOMPOSITION_DATA = """{decomposition_text}"""
_COMPOSITION_DATA = """{composition_text}"""
_FOLDING_DATA = """{folding_text}"""
_UPPERCASE_DATA = """{uppercase_text}"""


def _parse_combining() -> dict[int, int]:
    return {{
        int(scalar, 16): int(value)
        for scalar, value in (line.split(";") for line in _COMBINING_DATA.splitlines())
    }}


def _parse_decomposition() -> dict[int, tuple[bool, tuple[int, ...]]]:
    result: dict[int, tuple[bool, tuple[int, ...]]] = {{}}
    for line in _DECOMPOSITION_DATA.splitlines():
        scalar, kind, mapping = line.split(";")
        result[int(scalar, 16)] = (
            kind == "K",
            tuple(int(value, 16) for value in mapping.split(",")),
        )
    return result


def _parse_composition() -> dict[tuple[int, int], int]:
    result: dict[tuple[int, int], int] = {{}}
    for line in _COMPOSITION_DATA.splitlines():
        pair, composite = line.split(";")
        left, right = pair.split(",")
        result[(int(left, 16), int(right, 16))] = int(composite, 16)
    return result


def _parse_mapping(data: str) -> dict[int, tuple[int, ...]]:
    result: dict[int, tuple[int, ...]] = {{}}
    for line in data.splitlines():
        scalar, mapping = line.split(";")
        result[int(scalar, 16)] = tuple(
            int(value, 16) for value in mapping.split(",") if value
        )
    return result


_COMBINING = _parse_combining()
_DECOMPOSITION = _parse_decomposition()
_COMPOSITION = _parse_composition()
_FOLDING = _parse_mapping(_FOLDING_DATA)
_UPPERCASE = _parse_mapping(_UPPERCASE_DATA)

_S_BASE = 0xAC00
_L_BASE = 0x1100
_V_BASE = 0x1161
_T_BASE = 0x11A7
_L_COUNT = 19
_V_COUNT = 21
_T_COUNT = 28
_N_COUNT = _V_COUNT * _T_COUNT
_S_COUNT = _L_COUNT * _N_COUNT


def _decompose_scalar(scalar: int, compatibility: bool, output: list[int]) -> None:
    if _S_BASE <= scalar < _S_BASE + _S_COUNT:
        index = scalar - _S_BASE
        output.append(_L_BASE + index // _N_COUNT)
        output.append(_V_BASE + (index % _N_COUNT) // _T_COUNT)
        trailing = _T_BASE + index % _T_COUNT
        if trailing != _T_BASE:
            output.append(trailing)
        return
    row = _DECOMPOSITION.get(scalar)
    if row is None or (row[0] and not compatibility):
        output.append(scalar)
        return
    for mapped in row[1]:
        _decompose_scalar(mapped, compatibility, output)


def _canonical_order(scalars: list[int]) -> None:
    index = 0
    while index < len(scalars):
        if _COMBINING.get(scalars[index], 0) == 0:
            index += 1
            continue
        end = index + 1
        while end < len(scalars) and _COMBINING.get(scalars[end], 0) != 0:
            end += 1
        scalars[index:end] = sorted(
            scalars[index:end], key=lambda scalar: _COMBINING.get(scalar, 0)
        )
        index = end


def _compose_pair(left: int, right: int) -> int | None:
    if _L_BASE <= left < _L_BASE + _L_COUNT and _V_BASE <= right < _V_BASE + _V_COUNT:
        return _S_BASE + ((left - _L_BASE) * _V_COUNT + right - _V_BASE) * _T_COUNT
    if (
        _S_BASE <= left < _S_BASE + _S_COUNT
        and (left - _S_BASE) % _T_COUNT == 0
        and _T_BASE < right < _T_BASE + _T_COUNT
    ):
        return left + right - _T_BASE
    return _COMPOSITION.get((left, right))


def _normalize(value: str, compatibility: bool) -> str:
    decomposed: list[int] = []
    for character in value:
        _decompose_scalar(ord(character), compatibility, decomposed)
    _canonical_order(decomposed)
    if not decomposed:
        return ""
    output = [decomposed[0]]
    starter_index = 0
    starter = decomposed[0]
    last_class = 255 if _COMBINING.get(starter, 0) else 0
    for scalar in decomposed[1:]:
        combining_class = _COMBINING.get(scalar, 0)
        composite = None
        if last_class == 0 or last_class < combining_class:
            composite = _compose_pair(starter, scalar)
        if composite is not None:
            output[starter_index] = composite
            starter = composite
            continue
        output.append(scalar)
        if combining_class == 0:
            starter_index = len(output) - 1
            starter = scalar
        last_class = combining_class
    return "".join(chr(scalar) for scalar in output)


def nfc(value: str) -> str:
    """Return Unicode 17 NFC without consulting host Unicode tables."""
    return _normalize(value, False)


def nfkc(value: str) -> str:
    """Return Unicode 17 NFKC without consulting host Unicode tables."""
    return _normalize(value, True)


def casefold(value: str) -> str:
    """Return Unicode 17 locale-independent full default case folding."""
    return "".join(
        chr(mapped)
        for character in value
        for mapped in _FOLDING.get(ord(character), (ord(character),))
    )


def nfkc_casefold(value: str) -> str:
    """Apply the contract's Unicode 17 NFKC-then-full-fold operation."""
    return casefold(nfkc(value))


def full_uppercase(value: str) -> str:
    """Return Unicode 17 root-locale full uppercase mapping."""
    return "".join(
        chr(mapped)
        for character in value
        for mapped in _UPPERCASE.get(ord(character), (ord(character),))
    )
'''


def _csharp_raw(value: str) -> str:
    return f'"""\n{value}\n"""'


def _render_csharp(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    combining, decomposition, composition, folding, uppercase = tables
    combining_text = "\n".join(f"{cp:X};{ccc}" for cp, ccc in combining)
    decomposition_text = "\n".join(
        f"{cp:X};{'K' if compat else 'C'};{','.join(f'{value:X}' for value in mapping)}"
        for cp, compat, mapping in decomposition
    )
    composition_text = "\n".join(
        f"{left:X},{right:X};{result:X}" for left, right, result in composition
    )
    folding_text = _mapping_lines(folding)
    uppercase_text = _mapping_lines(uppercase)
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    return f'''// <auto-generated />
// Unicode {UNICODE_VERSION}; generated by code/scripts/generate_tracked_artifact_unicode17.py.
// Sources: {UCD_BASE}
// {hashes}
// Unicode License v3: every source and binary distribution carries the full
// notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

using System.Globalization;
using System.Text;

namespace CodingAdventures.BuildTool.CSharp;

internal static class TrackedArtifactUnicode17
{{
    internal const string Version = "{UNICODE_VERSION}";

    private static readonly string CombiningData = {_csharp_raw(combining_text)};
    private static readonly string DecompositionData = {_csharp_raw(decomposition_text)};
    private static readonly string CompositionData = {_csharp_raw(composition_text)};
    private static readonly string FoldingData = {_csharp_raw(folding_text)};
    private static readonly string UppercaseData = {_csharp_raw(uppercase_text)};

    private static readonly Dictionary<int, int> Combining = ParseCombining();
    private static readonly Dictionary<int, (bool Compatibility, int[] Mapping)> Decomposition = ParseDecomposition();
    private static readonly Dictionary<long, int> Composition = ParseComposition();
    private static readonly Dictionary<int, int[]> Folding = ParseMapping(FoldingData);
    private static readonly Dictionary<int, int[]> Uppercase = ParseMapping(UppercaseData);

    private const int SBase = 0xAC00;
    private const int LBase = 0x1100;
    private const int VBase = 0x1161;
    private const int TBase = 0x11A7;
    private const int LCount = 19;
    private const int VCount = 21;
    private const int TCount = 28;
    private const int NCount = VCount * TCount;
    private const int SCount = LCount * NCount;

    internal static string Nfc(string value) => Normalize(value, compatibility: false);

    internal static string Nfkc(string value) => Normalize(value, compatibility: true);

    internal static string NfkcCaseFold(string value) => CaseFold(Nfkc(value));

    internal static string CaseFold(string value) => Map(value, Folding);

    internal static string FullUppercase(string value) => Map(value, Uppercase);

    private static string Normalize(string value, bool compatibility)
    {{
        var decomposed = new List<int>();
        foreach (var rune in value.EnumerateRunes())
        {{
            DecomposeScalar(rune.Value, compatibility, decomposed);
        }}
        CanonicalOrder(decomposed);
        if (decomposed.Count == 0)
        {{
            return string.Empty;
        }}

        var output = new List<int> {{ decomposed[0] }};
        var starterIndex = 0;
        var starter = decomposed[0];
        var lastClass = CombiningClass(starter) == 0 ? 0 : 255;
        foreach (var scalar in decomposed.Skip(1))
        {{
            var combiningClass = CombiningClass(scalar);
            int? composite = null;
            if (lastClass == 0 || lastClass < combiningClass)
            {{
                composite = ComposePair(starter, scalar);
            }}
            if (composite is not null)
            {{
                output[starterIndex] = composite.Value;
                starter = composite.Value;
                continue;
            }}
            output.Add(scalar);
            if (combiningClass == 0)
            {{
                starterIndex = output.Count - 1;
                starter = scalar;
            }}
            lastClass = combiningClass;
        }}
        return FromScalars(output);
    }}

    private static void DecomposeScalar(int scalar, bool compatibility, List<int> output)
    {{
        if (scalar >= SBase && scalar < SBase + SCount)
        {{
            var index = scalar - SBase;
            output.Add(LBase + index / NCount);
            output.Add(VBase + index % NCount / TCount);
            var trailing = TBase + index % TCount;
            if (trailing != TBase)
            {{
                output.Add(trailing);
            }}
            return;
        }}
        if (!Decomposition.TryGetValue(scalar, out var row) || (row.Compatibility && !compatibility))
        {{
            output.Add(scalar);
            return;
        }}
        foreach (var mapped in row.Mapping)
        {{
            DecomposeScalar(mapped, compatibility, output);
        }}
    }}

    private static void CanonicalOrder(List<int> scalars)
    {{
        var index = 0;
        while (index < scalars.Count)
        {{
            if (CombiningClass(scalars[index]) == 0)
            {{
                index++;
                continue;
            }}
            var end = index + 1;
            while (end < scalars.Count && CombiningClass(scalars[end]) != 0)
            {{
                end++;
            }}
            for (var current = index + 1; current < end; current++)
            {{
                var value = scalars[current];
                var valueClass = CombiningClass(value);
                var insertion = current;
                while (insertion > index && CombiningClass(scalars[insertion - 1]) > valueClass)
                {{
                    scalars[insertion] = scalars[insertion - 1];
                    insertion--;
                }}
                scalars[insertion] = value;
            }}
            index = end;
        }}
    }}

    private static int? ComposePair(int left, int right)
    {{
        if (left >= LBase && left < LBase + LCount && right >= VBase && right < VBase + VCount)
        {{
            return SBase + ((left - LBase) * VCount + right - VBase) * TCount;
        }}
        if (left >= SBase && left < SBase + SCount && (left - SBase) % TCount == 0 && right > TBase && right < TBase + TCount)
        {{
            return left + right - TBase;
        }}
        return Composition.GetValueOrDefault(PairKey(left, right), 0) is var result && result != 0 ? result : null;
    }}

    private static int CombiningClass(int scalar) => Combining.GetValueOrDefault(scalar, 0);

    private static string Map(string value, IReadOnlyDictionary<int, int[]> table)
    {{
        var output = new StringBuilder(value.Length);
        foreach (var rune in value.EnumerateRunes())
        {{
            if (table.TryGetValue(rune.Value, out var mapping))
            {{
                foreach (var scalar in mapping)
                {{
                    output.Append(new Rune(scalar));
                }}
            }}
            else
            {{
                output.Append(rune);
            }}
        }}
        return output.ToString();
    }}

    private static string FromScalars(IEnumerable<int> scalars)
    {{
        var output = new StringBuilder();
        foreach (var scalar in scalars)
        {{
            output.Append(new Rune(scalar));
        }}
        return output.ToString();
    }}

    private static Dictionary<int, int> ParseCombining()
    {{
        var result = new Dictionary<int, int>();
        foreach (var line in Lines(CombiningData))
        {{
            var fields = line.Split(';');
            result.Add(ParseHex(fields[0]), int.Parse(fields[1], CultureInfo.InvariantCulture));
        }}
        return result;
    }}

    private static Dictionary<int, (bool Compatibility, int[] Mapping)> ParseDecomposition()
    {{
        var result = new Dictionary<int, (bool Compatibility, int[] Mapping)>();
        foreach (var line in Lines(DecompositionData))
        {{
            var fields = line.Split(';');
            result.Add(ParseHex(fields[0]), (fields[1] == "K", ParseHexList(fields[2])));
        }}
        return result;
    }}

    private static Dictionary<long, int> ParseComposition()
    {{
        var result = new Dictionary<long, int>();
        foreach (var line in Lines(CompositionData))
        {{
            var fields = line.Split(';');
            var pair = fields[0].Split(',');
            result.Add(PairKey(ParseHex(pair[0]), ParseHex(pair[1])), ParseHex(fields[1]));
        }}
        return result;
    }}

    private static Dictionary<int, int[]> ParseMapping(string data)
    {{
        var result = new Dictionary<int, int[]>();
        foreach (var line in Lines(data))
        {{
            var fields = line.Split(';');
            result.Add(ParseHex(fields[0]), ParseHexList(fields[1]));
        }}
        return result;
    }}

    private static IEnumerable<string> Lines(string data)
    {{
        using var reader = new StringReader(data);
        while (reader.ReadLine() is {{ }} line)
        {{
            if (line.Length > 0)
            {{
                yield return line;
            }}
        }}
    }}

    private static int[] ParseHexList(string value) => value.Split(',').Select(ParseHex).ToArray();

    private static int ParseHex(string value) => int.Parse(value, NumberStyles.HexNumber, CultureInfo.InvariantCulture);

    private static long PairKey(int left, int right) => ((long)left << 21) | (uint)right;
}}
'''


def _typescript_raw(value: str) -> str:
    return f"`{value}`"


def _render_typescript(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    combining, decomposition, composition, folding, uppercase = tables
    combining_text = "\n".join(f"{cp:X};{ccc}" for cp, ccc in combining)
    decomposition_text = "\n".join(
        f"{cp:X};{'K' if compat else 'C'};{','.join(f'{value:X}' for value in mapping)}"
        for cp, compat, mapping in decomposition
    )
    composition_text = "\n".join(
        f"{left:X},{right:X};{result:X}" for left, right, result in composition
    )
    folding_text = _mapping_lines(folding)
    uppercase_text = _mapping_lines(uppercase)
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    return f'''// Generated Unicode {UNICODE_VERSION} data and algorithms.
// DO NOT EDIT. Run `python code/scripts/generate_tracked_artifact_unicode17.py`.
// Sources: {UCD_BASE}
// {hashes}
// Unicode License v3: every source and binary distribution carries the full
// notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

export const UNICODE_VERSION = "{UNICODE_VERSION}";

const combiningData = {_typescript_raw(combining_text)};
const decompositionData = {_typescript_raw(decomposition_text)};
const compositionData = {_typescript_raw(composition_text)};
const foldingData = {_typescript_raw(folding_text)};
const uppercaseData = {_typescript_raw(uppercase_text)};

interface DecompositionRow {{
  readonly compatibility: boolean;
  readonly mapping: readonly number[];
}}

function lines(data: string): string[] {{
  return data.length === 0 ? [] : data.split("\\n");
}}

function parseHex(value: string): number {{
  return Number.parseInt(value, 16);
}}

function parseHexList(value: string): number[] {{
  return value.length === 0 ? [] : value.split(",").map(parseHex);
}}

function parseCombining(): Map<number, number> {{
  const result = new Map<number, number>();
  for (const line of lines(combiningData)) {{
    const [scalar, value] = line.split(";");
    result.set(parseHex(scalar), Number.parseInt(value, 10));
  }}
  return result;
}}

function parseDecomposition(): Map<number, DecompositionRow> {{
  const result = new Map<number, DecompositionRow>();
  for (const line of lines(decompositionData)) {{
    const [scalar, kind, mapping] = line.split(";");
    result.set(parseHex(scalar), {{
      compatibility: kind === "K",
      mapping: parseHexList(mapping),
    }});
  }}
  return result;
}}

function pairKey(left: number, right: number): number {{
  return left * 0x110000 + right;
}}

function parseComposition(): Map<number, number> {{
  const result = new Map<number, number>();
  for (const line of lines(compositionData)) {{
    const [pair, composite] = line.split(";");
    const [left, right] = pair.split(",");
    result.set(pairKey(parseHex(left), parseHex(right)), parseHex(composite));
  }}
  return result;
}}

function parseMapping(data: string): Map<number, readonly number[]> {{
  const result = new Map<number, readonly number[]>();
  for (const line of lines(data)) {{
    const [scalar, mapping] = line.split(";");
    result.set(parseHex(scalar), parseHexList(mapping));
  }}
  return result;
}}

const combining = parseCombining();
const decomposition = parseDecomposition();
const composition = parseComposition();
const folding = parseMapping(foldingData);
const uppercase = parseMapping(uppercaseData);

const sBase = 0xac00;
const lBase = 0x1100;
const vBase = 0x1161;
const tBase = 0x11a7;
const lCount = 19;
const vCount = 21;
const tCount = 28;
const nCount = vCount * tCount;
const sCount = lCount * nCount;

function combiningClass(scalar: number): number {{
  return combining.get(scalar) ?? 0;
}}

function scalarValues(value: string): number[] {{
  const result: number[] = [];
  for (const character of value) {{
    result.push(character.codePointAt(0)!);
  }}
  return result;
}}

function fromScalars(scalars: readonly number[]): string {{
  return scalars.map((scalar) => String.fromCodePoint(scalar)).join("");
}}

function decomposeScalar(
  scalar: number,
  compatibility: boolean,
  output: number[],
): void {{
  if (scalar >= sBase && scalar < sBase + sCount) {{
    const index = scalar - sBase;
    output.push(lBase + Math.floor(index / nCount));
    output.push(vBase + Math.floor((index % nCount) / tCount));
    const trailing = tBase + (index % tCount);
    if (trailing !== tBase) {{
      output.push(trailing);
    }}
    return;
  }}

  const row = decomposition.get(scalar);
  if (row === undefined || (row.compatibility && !compatibility)) {{
    output.push(scalar);
    return;
  }}
  for (const mapped of row.mapping) {{
    decomposeScalar(mapped, compatibility, output);
  }}
}}

function canonicalOrder(scalars: number[]): void {{
  let index = 0;
  while (index < scalars.length) {{
    if (combiningClass(scalars[index]) === 0) {{
      index += 1;
      continue;
    }}
    let end = index + 1;
    while (end < scalars.length && combiningClass(scalars[end]) !== 0) {{
      end += 1;
    }}
    for (let current = index + 1; current < end; current += 1) {{
      const value = scalars[current];
      const valueClass = combiningClass(value);
      let insertion = current;
      while (
        insertion > index &&
        combiningClass(scalars[insertion - 1]) > valueClass
      ) {{
        scalars[insertion] = scalars[insertion - 1];
        insertion -= 1;
      }}
      scalars[insertion] = value;
    }}
    index = end;
  }}
}}

function composePair(left: number, right: number): number | undefined {{
  if (
    left >= lBase &&
    left < lBase + lCount &&
    right >= vBase &&
    right < vBase + vCount
  ) {{
    return sBase + ((left - lBase) * vCount + right - vBase) * tCount;
  }}
  if (
    left >= sBase &&
    left < sBase + sCount &&
    (left - sBase) % tCount === 0 &&
    right > tBase &&
    right < tBase + tCount
  ) {{
    return left + right - tBase;
  }}
  return composition.get(pairKey(left, right));
}}

function normalize(value: string, compatibility: boolean): string {{
  const decomposed: number[] = [];
  for (const scalar of scalarValues(value)) {{
    decomposeScalar(scalar, compatibility, decomposed);
  }}
  canonicalOrder(decomposed);
  if (decomposed.length === 0) {{
    return "";
  }}

  const output = [decomposed[0]];
  let starterIndex = 0;
  let starter = decomposed[0];
  let lastClass = combiningClass(starter) === 0 ? 0 : 255;
  for (const scalar of decomposed.slice(1)) {{
    const scalarClass = combiningClass(scalar);
    const composite =
      lastClass === 0 || lastClass < scalarClass
        ? composePair(starter, scalar)
        : undefined;
    if (composite !== undefined) {{
      output[starterIndex] = composite;
      starter = composite;
      continue;
    }}
    output.push(scalar);
    if (scalarClass === 0) {{
      starterIndex = output.length - 1;
      starter = scalar;
    }}
    lastClass = scalarClass;
  }}
  return fromScalars(output);
}}

function mapScalars(
  value: string,
  table: ReadonlyMap<number, readonly number[]>,
): string {{
  const output: number[] = [];
  for (const scalar of scalarValues(value)) {{
    output.push(...(table.get(scalar) ?? [scalar]));
  }}
  return fromScalars(output);
}}

export function nfc(value: string): string {{
  return normalize(value, false);
}}

export function nfkc(value: string): string {{
  return normalize(value, true);
}}

export function casefold(value: string): string {{
  return mapScalars(value, folding);
}}

export function nfkcCasefold(value: string): string {{
  return casefold(nfkc(value));
}}

export function fullUppercase(value: string): string {{
  return mapScalars(value, uppercase);
}}
'''


_DART_UNICODE_BODY = r"""
final class _DecompositionRow {
  const _DecompositionRow(this.compatibility, this.mapping);
  final bool compatibility;
  final List<int> mapping;
}

List<String> _lines(String data) => data.isEmpty ? const [] : data.split('\n');
int _hex(String value) => int.parse(value, radix: 16);
List<int> _hexList(String value) =>
    value.isEmpty ? const [] : value.split(',').map(_hex).toList();

Map<int, int> _parseCombining() {
  final result = <int, int>{};
  for (final line in _lines(_combiningData)) {
    final fields = line.split(';');
    result[_hex(fields[0])] = int.parse(fields[1]);
  }
  return result;
}

Map<int, _DecompositionRow> _parseDecomposition() {
  final result = <int, _DecompositionRow>{};
  for (final line in _lines(_decompositionData)) {
    final fields = line.split(';');
    result[_hex(fields[0])] =
        _DecompositionRow(fields[1] == 'K', _hexList(fields[2]));
  }
  return result;
}

int _pairKey(int left, int right) => left * 0x110000 + right;

Map<int, int> _parseComposition() {
  final result = <int, int>{};
  for (final line in _lines(_compositionData)) {
    final fields = line.split(';');
    final pair = fields[0].split(',');
    result[_pairKey(_hex(pair[0]), _hex(pair[1]))] = _hex(fields[1]);
  }
  return result;
}

Map<int, List<int>> _parseMapping(String data) {
  final result = <int, List<int>>{};
  for (final line in _lines(data)) {
    final fields = line.split(';');
    result[_hex(fields[0])] = _hexList(fields[1]);
  }
  return result;
}

final _combining = _parseCombining();
final _decomposition = _parseDecomposition();
final _composition = _parseComposition();
final _folding = _parseMapping(_foldingData);
final _uppercase = _parseMapping(_uppercaseData);

const _sBase = 0xac00;
const _lBase = 0x1100;
const _vBase = 0x1161;
const _tBase = 0x11a7;
const _lCount = 19;
const _vCount = 21;
const _tCount = 28;
const _nCount = _vCount * _tCount;
const _sCount = _lCount * _nCount;

int _combiningClass(int scalar) => _combining[scalar] ?? 0;

void _decomposeScalar(int scalar, bool compatibility, List<int> output) {
  if (scalar >= _sBase && scalar < _sBase + _sCount) {
    final index = scalar - _sBase;
    output.add(_lBase + index ~/ _nCount);
    output.add(_vBase + (index % _nCount) ~/ _tCount);
    final trailing = _tBase + index % _tCount;
    if (trailing != _tBase) output.add(trailing);
    return;
  }
  final row = _decomposition[scalar];
  if (row == null || (row.compatibility && !compatibility)) {
    output.add(scalar);
    return;
  }
  for (final mapped in row.mapping) {
    _decomposeScalar(mapped, compatibility, output);
  }
}

void _canonicalOrder(List<int> scalars) {
  var index = 0;
  while (index < scalars.length) {
    if (_combiningClass(scalars[index]) == 0) {
      index++;
      continue;
    }
    var end = index + 1;
    while (end < scalars.length && _combiningClass(scalars[end]) != 0) end++;
    for (var current = index + 1; current < end; current++) {
      final value = scalars[current];
      final valueClass = _combiningClass(value);
      var insertion = current;
      while (insertion > index &&
          _combiningClass(scalars[insertion - 1]) > valueClass) {
        scalars[insertion] = scalars[insertion - 1];
        insertion--;
      }
      scalars[insertion] = value;
    }
    index = end;
  }
}

int? _composePair(int left, int right) {
  if (left >= _lBase &&
      left < _lBase + _lCount &&
      right >= _vBase &&
      right < _vBase + _vCount) {
    return _sBase + ((left - _lBase) * _vCount + right - _vBase) * _tCount;
  }
  if (left >= _sBase &&
      left < _sBase + _sCount &&
      (left - _sBase) % _tCount == 0 &&
      right > _tBase &&
      right < _tBase + _tCount) {
    return left + right - _tBase;
  }
  return _composition[_pairKey(left, right)];
}

String _normalize(String value, bool compatibility) {
  final decomposed = <int>[];
  for (final scalar in value.runes) {
    _decomposeScalar(scalar, compatibility, decomposed);
  }
  _canonicalOrder(decomposed);
  if (decomposed.isEmpty) return '';
  final output = <int>[decomposed.first];
  var starterIndex = 0;
  var starter = decomposed.first;
  var lastClass = _combiningClass(starter) == 0 ? 0 : 255;
  for (final scalar in decomposed.skip(1)) {
    final scalarClass = _combiningClass(scalar);
    final composite = lastClass == 0 || lastClass < scalarClass
        ? _composePair(starter, scalar)
        : null;
    if (composite != null) {
      output[starterIndex] = composite;
      starter = composite;
      continue;
    }
    output.add(scalar);
    if (scalarClass == 0) {
      starterIndex = output.length - 1;
      starter = scalar;
    }
    lastClass = scalarClass;
  }
  return String.fromCharCodes(output);
}

String _mapScalars(String value, Map<int, List<int>> table) {
  final output = <int>[];
  for (final scalar in value.runes) output.addAll(table[scalar] ?? [scalar]);
  return String.fromCharCodes(output);
}

/// Source-embedded Unicode 17 normalization and full-casing substrate.
abstract final class TrackedArtifactUnicode17 {
  static const unicodeVersion = '17.0.0';
  static String nfc(String value) => _normalize(value, false);
  static String nfkc(String value) => _normalize(value, true);
  static String casefold(String value) => _mapScalars(value, _folding);
  static String nfkcCasefold(String value) => casefold(nfkc(value));
  static String fullUppercase(String value) => _mapScalars(value, _uppercase);
}
"""


def _render_dart(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    combining, decomposition, composition, folding, uppercase = tables
    combining_text = "\n".join(f"{cp:X};{ccc}" for cp, ccc in combining)
    decomposition_text = "\n".join(
        f"{cp:X};{'K' if compat else 'C'};{','.join(f'{value:X}' for value in mapping)}"
        for cp, compat, mapping in decomposition
    )
    composition_text = "\n".join(
        f"{left:X},{right:X};{result:X}" for left, right, result in composition
    )
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    header = f"""// Generated Unicode {UNICODE_VERSION} data and algorithms.
// DO NOT EDIT. Run `python code/scripts/generate_tracked_artifact_unicode17.py`.
// Sources: {UCD_BASE}
// {hashes}
// Unicode License v3: every source and binary distribution carries the full
// notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

const _combiningData = r\'''{combining_text}\''';
const _decompositionData = r\'''{decomposition_text}\''';
const _compositionData = r\'''{composition_text}\''';
const _foldingData = r\'''{_mapping_lines(folding)}\''';
const _uppercaseData = r\'''{_mapping_lines(uppercase)}\''';
"""
    return header + _DART_UNICODE_BODY


def _render_ruby(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    """Render the process-free Ruby implementation from the pinned UCD rows."""
    combining, decomposition, composition, folding, uppercase = tables
    combining_text = "\n".join(f"      {cp:X};{ccc}" for cp, ccc in combining)
    decomposition_text = "\n".join(
        f"      {cp:X};{'K' if compat else 'C'};{','.join(f'{value:X}' for value in mapping)}"
        for cp, compat, mapping in decomposition
    )
    composition_text = "\n".join(
        f"      {left:X},{right:X};{result:X}" for left, right, result in composition
    )
    folding_text = "\n".join(
        f"      {line}" for line in _mapping_lines(folding).splitlines()
    )
    uppercase_text = "\n".join(
        f"      {line}" for line in _mapping_lines(uppercase).splitlines()
    )
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    header = f'''# frozen_string_literal: true

# Generated Unicode {UNICODE_VERSION} data and algorithms.
# DO NOT EDIT. Run `python code/scripts/generate_tracked_artifact_unicode17.py`.
# Sources: {UCD_BASE}
# {hashes}
# Unicode License v3: every source and binary distribution carries the full
# notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

module BuildTool
  # A deliberately source-embedded Unicode snapshot for validation policy.
  #
  # Ruby's host tables move with the runtime. Keeping normalization and casing
  # here makes one validator result independent of the installed Ruby version.
  module TrackedArtifactUnicode17
    module_function

    UNICODE_VERSION = "{UNICODE_VERSION}"

    COMBINING_DATA = <<~UNICODE_COMBINING
{combining_text}
    UNICODE_COMBINING
    DECOMPOSITION_DATA = <<~UNICODE_DECOMPOSITION
{decomposition_text}
    UNICODE_DECOMPOSITION
    COMPOSITION_DATA = <<~UNICODE_COMPOSITION
{composition_text}
    UNICODE_COMPOSITION
    FOLDING_DATA = <<~UNICODE_FOLDING
{folding_text}
    UNICODE_FOLDING
    UPPERCASE_DATA = <<~UNICODE_UPPERCASE
{uppercase_text}
    UNICODE_UPPERCASE
'''
    body = r"""
    COMBINING_DATA.freeze
    DECOMPOSITION_DATA.freeze
    COMPOSITION_DATA.freeze
    FOLDING_DATA.freeze
    UPPERCASE_DATA.freeze

    S_BASE = 0xAC00
    L_BASE = 0x1100
    V_BASE = 0x1161
    T_BASE = 0x11A7
    L_COUNT = 19
    V_COUNT = 21
    T_COUNT = 28
    N_COUNT = V_COUNT * T_COUNT
    S_COUNT = L_COUNT * N_COUNT

    def data_lines(data)
      data.each_line(chomp: true).reject(&:empty?)
    end

    def parse_hex_list(value)
      return [] if value.empty?

      value.split(",").map { |item| Integer(item, 16) }
    end

    def parse_combining
      data_lines(COMBINING_DATA).to_h do |line|
        scalar, value = line.split(";", 2)
        [Integer(scalar, 16), Integer(value, 10)]
      end.freeze
    end

    def parse_decomposition
      data_lines(DECOMPOSITION_DATA).to_h do |line|
        scalar, kind, mapping = line.split(";", 3)
        [Integer(scalar, 16), [kind == "K", parse_hex_list(mapping).freeze].freeze]
      end.freeze
    end

    def pair_key(left, right)
      (left * 0x110000) + right
    end

    def parse_composition
      data_lines(COMPOSITION_DATA).to_h do |line|
        pair, composite = line.split(";", 2)
        left, right = pair.split(",", 2)
        [pair_key(Integer(left, 16), Integer(right, 16)), Integer(composite, 16)]
      end.freeze
    end

    def parse_mapping(data)
      data_lines(data).to_h do |line|
        scalar, mapping = line.split(";", 2)
        [Integer(scalar, 16), parse_hex_list(mapping).freeze]
      end.freeze
    end

    COMBINING = parse_combining
    DECOMPOSITION = parse_decomposition
    COMPOSITION = parse_composition
    FOLDING = parse_mapping(FOLDING_DATA)
    UPPERCASE = parse_mapping(UPPERCASE_DATA)

    def combining_class(scalar)
      COMBINING.fetch(scalar, 0)
    end

    def decompose_scalar(scalar, compatibility, output)
      if scalar >= S_BASE && scalar < S_BASE + S_COUNT
        index = scalar - S_BASE
        output << L_BASE + (index / N_COUNT)
        output << V_BASE + ((index % N_COUNT) / T_COUNT)
        trailing = T_BASE + (index % T_COUNT)
        output << trailing unless trailing == T_BASE
        return
      end

      row = DECOMPOSITION[scalar]
      if row.nil? || (row[0] && !compatibility)
        output << scalar
        return
      end
      row[1].each { |mapped| decompose_scalar(mapped, compatibility, output) }
    end

    def canonical_order(scalars)
      index = 0
      while index < scalars.length
        if combining_class(scalars[index]).zero?
          index += 1
          next
        end

        ending = index + 1
        ending += 1 while ending < scalars.length && !combining_class(scalars[ending]).zero?
        ((index + 1)...ending).each do |current|
          value = scalars[current]
          value_class = combining_class(value)
          insertion = current
          while insertion > index && combining_class(scalars[insertion - 1]) > value_class
            scalars[insertion] = scalars[insertion - 1]
            insertion -= 1
          end
          scalars[insertion] = value
        end
        index = ending
      end
    end

    def compose_pair(left, right)
      if left >= L_BASE && left < L_BASE + L_COUNT &&
          right >= V_BASE && right < V_BASE + V_COUNT
        return S_BASE + (((left - L_BASE) * V_COUNT) + right - V_BASE) * T_COUNT
      end
      if left >= S_BASE && left < S_BASE + S_COUNT &&
          ((left - S_BASE) % T_COUNT).zero? && right > T_BASE && right < T_BASE + T_COUNT
        return left + right - T_BASE
      end

      COMPOSITION[pair_key(left, right)]
    end

    def normalize(value, compatibility)
      decomposed = []
      value.codepoints.each { |scalar| decompose_scalar(scalar, compatibility, decomposed) }
      canonical_order(decomposed)
      return "" if decomposed.empty?

      output = [decomposed[0]]
      starter_index = 0
      starter = decomposed[0]
      last_class = combining_class(starter).zero? ? 0 : 255
      decomposed.drop(1).each do |scalar|
        scalar_class = combining_class(scalar)
        composite = compose_pair(starter, scalar) if last_class.zero? || last_class < scalar_class
        unless composite.nil?
          output[starter_index] = composite
          starter = composite
          next
        end

        output << scalar
        if scalar_class.zero?
          starter_index = output.length - 1
          starter = scalar
        end
        last_class = scalar_class
      end
      output.pack("U*")
    end

    def map_scalars(value, table)
      value.codepoints.flat_map { |scalar| table.fetch(scalar, [scalar]) }.pack("U*")
    end

    def nfc(value)
      normalize(value, false)
    end

    def nfkc(value)
      normalize(value, true)
    end

    def casefold(value)
      map_scalars(value, FOLDING)
    end

    def nfkc_casefold(value)
      casefold(nfkc(value))
    end

    def full_uppercase(value)
      map_scalars(value, UPPERCASE)
    end
  end
end
"""
    return header + body


def _render_elixir(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    """Render the process-free Elixir implementation from the pinned UCD rows."""
    combining, decomposition, composition, folding, uppercase = tables

    combining_text = ",\n".join(
        f"    0x{scalar:X} => {combining_class}"
        for scalar, combining_class in combining
    )

    decomposition_rows = []
    for scalar, compatibility, mapping in decomposition:
        rendered_mapping = ", ".join(f"0x{value:X}" for value in mapping)
        row = (
            f"    0x{scalar:X} => "
            f"{{{str(compatibility).lower()}, [{rendered_mapping}]}}"
        )
        if len(row) <= 98:
            decomposition_rows.append(row)
        else:
            mapping_lines = ",\n".join(f"         0x{value:X}" for value in mapping)
            decomposition_rows.append(
                f"    0x{scalar:X} =>\n"
                f"      {{{str(compatibility).lower()},\n"
                f"       [\n{mapping_lines}\n       ]}}"
            )
    decomposition_text = ",\n".join(decomposition_rows)

    composition_text = ",\n".join(
        f"    0x{(left * 0x110000) + right:X} => 0x{result:X}"
        for left, right, result in composition
    )
    folding_text = ",\n".join(
        f"    0x{scalar:X} => [{', '.join(f'0x{value:X}' for value in mapping)}]"
        for scalar, mapping in folding
    )
    uppercase_text = ",\n".join(
        f"    0x{scalar:X} => [{', '.join(f'0x{value:X}' for value in mapping)}]"
        for scalar, mapping in uppercase
    )
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    header = f'''# Generated Unicode {UNICODE_VERSION} data and algorithms.
# DO NOT EDIT. Run `python code/scripts/generate_tracked_artifact_unicode17.py`.
# Sources: {UCD_BASE}
# {hashes}
# Unicode License v3: every source and binary distribution carries the full
# notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

defmodule BuildTool.TrackedArtifactUnicode17 do
  @moduledoc false

  # Elixir and Erlang host tables move with the runtime. These generated maps
  # keep validation results independent of the installed BEAM version.
  @unicode_version "{UNICODE_VERSION}"
  @combining %{{
{combining_text}
  }}
  @decomposition %{{
{decomposition_text}
  }}
  @composition %{{
{composition_text}
  }}
  @folding %{{
{folding_text}
  }}
  @uppercase %{{
{uppercase_text}
  }}
'''
    body = r"""
  @s_base 0xAC00
  @l_base 0x1100
  @v_base 0x1161
  @t_base 0x11A7
  @l_count 19
  @v_count 21
  @t_count 28
  @n_count @v_count * @t_count
  @s_count @l_count * @n_count

  def unicode_version, do: @unicode_version

  def nfc(value), do: normalize(value, false)
  def nfkc(value), do: normalize(value, true)
  def casefold(value), do: map_scalars(value, @folding)
  def nfkc_casefold(value), do: value |> nfkc() |> casefold()
  def full_uppercase(value), do: map_scalars(value, @uppercase)

  defp combining_class(scalar), do: Map.get(@combining, scalar, 0)

  defp decompose_scalar(scalar, _compatibility)
       when scalar >= @s_base and scalar < @s_base + @s_count do
    index = scalar - @s_base
    leading = @l_base + div(index, @n_count)
    vowel = @v_base + div(rem(index, @n_count), @t_count)
    trailing = @t_base + rem(index, @t_count)

    if trailing == @t_base do
      [leading, vowel]
    else
      [leading, vowel, trailing]
    end
  end

  defp decompose_scalar(scalar, compatibility) do
    case Map.get(@decomposition, scalar) do
      nil ->
        [scalar]

      {true, _mapping} when not compatibility ->
        [scalar]

      {_compatibility_mapping, mapping} ->
        Enum.flat_map(mapping, &decompose_scalar(&1, compatibility))
    end
  end

  defp canonical_order(scalars) do
    Enum.reduce(scalars, [], fn scalar, ordered ->
      scalar_class = combining_class(scalar)

      if scalar_class == 0 do
        ordered ++ [scalar]
      else
        insert_combining(ordered, scalar, scalar_class)
      end
    end)
  end

  defp insert_combining(ordered, scalar, scalar_class) do
    {later, earlier_reversed} =
      ordered
      |> Enum.reverse()
      |> Enum.split_while(fn previous ->
        previous_class = combining_class(previous)
        previous_class != 0 and previous_class > scalar_class
      end)

    Enum.reverse(earlier_reversed) ++ [scalar] ++ Enum.reverse(later)
  end

  defp pair_key(left, right), do: left * 0x110000 + right

  defp compose_pair(left, right)
       when left >= @l_base and left < @l_base + @l_count and
              right >= @v_base and right < @v_base + @v_count do
    @s_base + ((left - @l_base) * @v_count + right - @v_base) * @t_count
  end

  defp compose_pair(left, right)
       when left >= @s_base and left < @s_base + @s_count and
              rem(left - @s_base, @t_count) == 0 and right > @t_base and
              right < @t_base + @t_count do
    left + right - @t_base
  end

  defp compose_pair(left, right), do: Map.get(@composition, pair_key(left, right))

  defp compose([]), do: []

  defp compose([first | rest]) do
    last_class = if combining_class(first) == 0, do: 0, else: 255

    {output, _starter_index, _starter, _last_class} =
      Enum.reduce(rest, {[first], 0, first, last_class}, fn scalar,
                                                            {output, starter_index, starter,
                                                             previous_class} ->
        scalar_class = combining_class(scalar)

        composite =
          if previous_class == 0 or previous_class < scalar_class do
            compose_pair(starter, scalar)
          end

        if is_nil(composite) do
          output = output ++ [scalar]

          if scalar_class == 0 do
            {output, length(output) - 1, scalar, scalar_class}
          else
            {output, starter_index, starter, scalar_class}
          end
        else
          {List.replace_at(output, starter_index, composite), starter_index, composite,
           previous_class}
        end
      end)

    output
  end

  defp normalize(value, compatibility) do
    value
    |> String.to_charlist()
    |> Enum.flat_map(&decompose_scalar(&1, compatibility))
    |> canonical_order()
    |> compose()
    |> List.to_string()
  end

  defp map_scalars(value, table) do
    value
    |> String.to_charlist()
    |> Enum.flat_map(fn scalar -> Map.get(table, scalar, [scalar]) end)
    |> List.to_string()
  end
end
"""
    return header + body


def _render_lua(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    """Render the process-free Lua implementation from the pinned UCD rows."""
    combining, decomposition, composition, folding, uppercase = tables
    combining_text = "\n".join(f"{cp:X};{ccc}" for cp, ccc in combining)
    decomposition_text = "\n".join(
        f"{cp:X};{'K' if compat else 'C'};{','.join(f'{value:X}' for value in mapping)}"
        for cp, compat, mapping in decomposition
    )
    composition_text = "\n".join(
        f"{left:X},{right:X};{result:X}" for left, right, result in composition
    )
    folding_text = _mapping_lines(folding)
    uppercase_text = _mapping_lines(uppercase)
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    header = f'''-- Generated Unicode {UNICODE_VERSION} data and algorithms.
-- DO NOT EDIT. Run `python code/scripts/generate_tracked_artifact_unicode17.py`.
-- Sources: {UCD_BASE}
-- {hashes}
-- Unicode License v3: every source and binary distribution carries the full
-- notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

-- Lua's host runtime has no pinned normalization or full-casing tables. These
-- source-embedded rows keep validator results independent of installed modules.
local Unicode = {{}}

Unicode.UNICODE_VERSION = "{UNICODE_VERSION}"

local COMBINING_DATA = [[
{combining_text}
]]
local DECOMPOSITION_DATA = [[
{decomposition_text}
]]
local COMPOSITION_DATA = [[
{composition_text}
]]
local FOLDING_DATA = [[
{folding_text}
]]
local UPPERCASE_DATA = [[
{uppercase_text}
]]
'''
    body = r"""
local S_BASE = 0xAC00
local L_BASE = 0x1100
local V_BASE = 0x1161
local T_BASE = 0x11A7
local L_COUNT = 19
local V_COUNT = 21
local T_COUNT = 28
local N_COUNT = V_COUNT * T_COUNT
local S_COUNT = L_COUNT * N_COUNT

local function data_lines(data)
    return data:gmatch("[^\n]+")
end

local function parse_hex_list(value)
    local values = {}
    for item in value:gmatch("[^,]+") do
        values[#values + 1] = assert(tonumber(item, 16))
    end
    return values
end

local function parse_combining()
    local result = {}
    for line in data_lines(COMBINING_DATA) do
        local scalar, value = line:match("^([^;]+);([^;]+)$")
        result[assert(tonumber(scalar, 16))] = assert(tonumber(value, 10))
    end
    return result
end

local function parse_decomposition()
    local result = {}
    for line in data_lines(DECOMPOSITION_DATA) do
        local scalar, kind, mapping = line:match("^([^;]+);([^;]+);(.*)$")
        result[assert(tonumber(scalar, 16))] = {
            compatibility = kind == "K",
            mapping = parse_hex_list(mapping),
        }
    end
    return result
end

local function pair_key(left, right)
    return left * 0x110000 + right
end

local function parse_composition()
    local result = {}
    for line in data_lines(COMPOSITION_DATA) do
        local left, right, composite = line:match("^([^,]+),([^;]+);([^;]+)$")
        result[pair_key(assert(tonumber(left, 16)), assert(tonumber(right, 16)))] =
            assert(tonumber(composite, 16))
    end
    return result
end

local function parse_mapping(data)
    local result = {}
    for line in data_lines(data) do
        local scalar, mapping = line:match("^([^;]+);(.*)$")
        result[assert(tonumber(scalar, 16))] = parse_hex_list(mapping)
    end
    return result
end

local COMBINING = parse_combining()
local DECOMPOSITION = parse_decomposition()
local COMPOSITION = parse_composition()
local FOLDING = parse_mapping(FOLDING_DATA)
local UPPERCASE = parse_mapping(UPPERCASE_DATA)

local function combining_class(scalar)
    return COMBINING[scalar] or 0
end

local function decompose_scalar(scalar, compatibility, output)
    if scalar >= S_BASE and scalar < S_BASE + S_COUNT then
        local index = scalar - S_BASE
        output[#output + 1] = L_BASE + index // N_COUNT
        output[#output + 1] = V_BASE + (index % N_COUNT) // T_COUNT
        local trailing = T_BASE + index % T_COUNT
        if trailing ~= T_BASE then
            output[#output + 1] = trailing
        end
        return
    end

    local row = DECOMPOSITION[scalar]
    if row == nil or (row.compatibility and not compatibility) then
        output[#output + 1] = scalar
        return
    end
    for _, mapped in ipairs(row.mapping) do
        decompose_scalar(mapped, compatibility, output)
    end
end

local function canonical_order(scalars)
    local index = 1
    while index <= #scalars do
        if combining_class(scalars[index]) == 0 then
            index = index + 1
        else
            local ending = index + 1
            while ending <= #scalars and combining_class(scalars[ending]) ~= 0 do
                ending = ending + 1
            end
            for current = index + 1, ending - 1 do
                local value = scalars[current]
                local value_class = combining_class(value)
                local insertion = current
                while insertion > index and
                    combining_class(scalars[insertion - 1]) > value_class
                do
                    scalars[insertion] = scalars[insertion - 1]
                    insertion = insertion - 1
                end
                scalars[insertion] = value
            end
            index = ending
        end
    end
end

local function compose_pair(left, right)
    if left >= L_BASE and left < L_BASE + L_COUNT and
        right >= V_BASE and right < V_BASE + V_COUNT
    then
        return S_BASE + ((left - L_BASE) * V_COUNT + right - V_BASE) * T_COUNT
    end
    if left >= S_BASE and left < S_BASE + S_COUNT and
        (left - S_BASE) % T_COUNT == 0 and right > T_BASE and
        right < T_BASE + T_COUNT
    then
        return left + right - T_BASE
    end
    return COMPOSITION[pair_key(left, right)]
end

local function from_scalars(scalars)
    local chunks = {}
    for index, scalar in ipairs(scalars) do
        chunks[index] = utf8.char(scalar)
    end
    return table.concat(chunks)
end

local function normalize(value, compatibility)
    local decomposed = {}
    for _, scalar in utf8.codes(value) do
        decompose_scalar(scalar, compatibility, decomposed)
    end
    canonical_order(decomposed)
    if #decomposed == 0 then
        return ""
    end

    local output = {decomposed[1]}
    local starter_index = 1
    local starter = decomposed[1]
    local last_class = combining_class(starter) == 0 and 0 or 255
    for index = 2, #decomposed do
        local scalar = decomposed[index]
        local scalar_class = combining_class(scalar)
        local composite
        if last_class == 0 or last_class < scalar_class then
            composite = compose_pair(starter, scalar)
        end
        if composite ~= nil then
            output[starter_index] = composite
            starter = composite
        else
            output[#output + 1] = scalar
            if scalar_class == 0 then
                starter_index = #output
                starter = scalar
            end
            last_class = scalar_class
        end
    end
    return from_scalars(output)
end

local function map_scalars(value, mapping)
    local output = {}
    for _, scalar in utf8.codes(value) do
        local mapped = mapping[scalar]
        if mapped == nil then
            output[#output + 1] = scalar
        else
            for _, mapped_scalar in ipairs(mapped) do
                output[#output + 1] = mapped_scalar
            end
        end
    end
    return from_scalars(output)
end

function Unicode.nfc(value)
    return normalize(value, false)
end

function Unicode.nfkc(value)
    return normalize(value, true)
end

function Unicode.casefold(value)
    return map_scalars(value, FOLDING)
end

function Unicode.nfkc_casefold(value)
    return Unicode.casefold(Unicode.nfkc(value))
end

function Unicode.full_uppercase(value)
    return map_scalars(value, UPPERCASE)
end

return Unicode
"""
    return header + body


def _render_haskell(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    """Render the process-free Haskell implementation from pinned UCD rows."""
    combining, decomposition, composition, folding, uppercase = tables

    def mapping(values: tuple[int, ...]) -> str:
        return "[" + ", ".join(f"0x{value:X}" for value in values) + "]"

    def int_map(rows: list[str]) -> str:
        if not rows:
            return "IntMap.empty"
        return "IntMap.fromDistinctAscList\n    [ " + "\n    , ".join(rows) + "\n    ]"

    combining_text = int_map(
        [f"(0x{scalar:X}, {combining_class})" for scalar, combining_class in combining]
    )
    decomposition_text = int_map(
        [
            f"(0x{scalar:X}, ({compatibility!s}, {mapping(values)}))"
            for scalar, compatibility, values in decomposition
        ]
    )
    composition_text = (
        "Map.fromDistinctAscList\n    [ "
        + "\n    , ".join(
            f"((0x{left:X}, 0x{right:X}), 0x{result:X})"
            for left, right, result in composition
        )
        + "\n    ]"
    )
    folding_text = int_map(
        [f"(0x{scalar:X}, {mapping(values)})" for scalar, values in folding]
    )
    uppercase_text = int_map(
        [f"(0x{scalar:X}, {mapping(values)})" for scalar, values in uppercase]
    )
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    return f'''-- Generated Unicode {UNICODE_VERSION} data and algorithms.
-- DO NOT EDIT. Run `python code/scripts/generate_tracked_artifact_unicode17.py`.
-- Sources: {UCD_BASE}
-- {hashes}
-- Unicode License v3: every source and binary distribution carries the full
-- notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

module TrackedArtifactUnicode17
    ( casefold
    , fullUppercase
    , nfc
    , nfkc
    , nfkcCasefold
    , unicodeVersion
    ) where

import Data.Char (chr, ord)
import Data.List (foldl')
import qualified Data.IntMap.Strict as IntMap
import Data.IntMap.Strict (IntMap)
import Data.Maybe (fromMaybe)
import qualified Data.Map.Strict as Map

-- Host Unicode tables move with GHC. These source-embedded rows keep the
-- tracked-artifact policy stable across compiler and operating-system updates.
unicodeVersion :: String
unicodeVersion = "{UNICODE_VERSION}"

combining :: IntMap Int
combining = {combining_text}

decomposition :: IntMap (Bool, [Int])
decomposition = {decomposition_text}

composition :: Map.Map (Int, Int) Int
composition = {composition_text}

folding :: IntMap [Int]
folding = {folding_text}

uppercase :: IntMap [Int]
uppercase = {uppercase_text}

sBase, lBase, vBase, tBase, lCount, vCount, tCount, nCount, sCount :: Int
sBase = 0xAC00
lBase = 0x1100
vBase = 0x1161
tBase = 0x11A7
lCount = 19
vCount = 21
tCount = 28
nCount = vCount * tCount
sCount = lCount * nCount

combiningClass :: Int -> Int
combiningClass scalar = IntMap.findWithDefault 0 scalar combining

decomposeScalar :: Bool -> Int -> [Int]
decomposeScalar compatibility scalar
    | scalar >= sBase && scalar < sBase + sCount =
        let index = scalar - sBase
            leading = lBase + index `div` nCount
            vowel = vBase + (index `mod` nCount) `div` tCount
            trailing = tBase + index `mod` tCount
         in if trailing == tBase then [leading, vowel] else [leading, vowel, trailing]
    | otherwise =
        case IntMap.lookup scalar decomposition of
            Nothing -> [scalar]
            Just (isCompatibility, _)
                | isCompatibility && not compatibility -> [scalar]
            Just (_, values) -> concatMap (decomposeScalar compatibility) values

canonicalOrder :: [Int] -> [Int]
canonicalOrder = foldl' insertScalar []
  where
    insertScalar ordered scalar
        | scalarClass == 0 = ordered ++ [scalar]
        | otherwise =
            let (later, earlierReversed) =
                    span
                        (\\previous ->
                            let previousClass = combiningClass previous
                             in previousClass /= 0 && previousClass > scalarClass
                        )
                        (reverse ordered)
             in reverse earlierReversed ++ [scalar] ++ reverse later
      where
        scalarClass = combiningClass scalar

composePair :: Int -> Int -> Maybe Int
composePair left right
    | left >= lBase && left < lBase + lCount
        && right >= vBase && right < vBase + vCount =
        Just (sBase + (((left - lBase) * vCount) + right - vBase) * tCount)
    | left >= sBase && left < sBase + sCount
        && (left - sBase) `mod` tCount == 0
        && right > tBase && right < tBase + tCount =
        Just (left + right - tBase)
    | otherwise = Map.lookup (left, right) composition

replaceAt :: Int -> Int -> [Int] -> [Int]
replaceAt index replacement values =
    take index values ++ [replacement] ++ drop (index + 1) values

compose :: [Int] -> [Int]
compose [] = []
compose (first : rest) =
    let initialClass = if combiningClass first == 0 then 0 else 255
        (output, _, _, _) =
            foldl' composeScalar ([first], 0, first, initialClass) rest
     in output
  where
    composeScalar (output, starterIndex, starter, lastClass) scalar =
        let scalarClass = combiningClass scalar
            composite =
                if lastClass == 0 || lastClass < scalarClass
                    then composePair starter scalar
                    else Nothing
         in case composite of
                Just value ->
                    (replaceAt starterIndex value output, starterIndex, value, lastClass)
                Nothing ->
                    let extended = output ++ [scalar]
                     in if scalarClass == 0
                            then (extended, length output, scalar, scalarClass)
                            else (extended, starterIndex, starter, scalarClass)

normalize :: Bool -> String -> String
normalize compatibility =
    map chr
        . compose
        . canonicalOrder
        . concatMap (decomposeScalar compatibility . ord)

mapScalars :: IntMap [Int] -> String -> String
mapScalars table =
    map chr
        . concatMap (\\value -> fromMaybe [value] (IntMap.lookup value table))
        . map ord

nfc :: String -> String
nfc = normalize False

nfkc :: String -> String
nfkc = normalize True

casefold :: String -> String
casefold = mapScalars folding

nfkcCasefold :: String -> String
nfkcCasefold = casefold . nfkc

fullUppercase :: String -> String
fullUppercase = mapScalars uppercase
'''


def _render_swift(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    """Render the process-free Swift implementation from pinned UCD rows."""
    combining, decomposition, composition, folding, uppercase = tables
    combining_text = "\n".join(
        f"{scalar:X};{combining_class}" for scalar, combining_class in combining
    )
    decomposition_text = "\n".join(
        f"{scalar:X};{'K' if compatibility else 'C'};"
        f"{','.join(f'{value:X}' for value in values)}"
        for scalar, compatibility, values in decomposition
    )
    composition_text = "\n".join(
        f"{left:X},{right:X};{result:X}" for left, right, result in composition
    )
    folding_text = _mapping_lines(folding)
    uppercase_text = _mapping_lines(uppercase)
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    return f'''// Generated Unicode {UNICODE_VERSION} data and algorithms.
// DO NOT EDIT. Run `python code/scripts/generate_tracked_artifact_unicode17.py`.
// Sources: {UCD_BASE}
// {hashes}
// Unicode License v3: every source and binary distribution carries the full
// notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

// Host Unicode tables move with Swift. These source-embedded rows keep the
// tracked-artifact policy stable across compiler and operating-system updates.
enum TrackedArtifactUnicode17 {{
    static let unicodeVersion = "{UNICODE_VERSION}"

    private struct Decomposition {{
        let compatibility: Bool
        let scalars: [UInt32]
    }}

    private static let combining: [UInt32: UInt32] = parseCombining("""
{combining_text}
""")

    private static let decomposition: [UInt32: Decomposition] = parseDecomposition("""
{decomposition_text}
""")

    private static let composition: [UInt64: UInt32] = parseComposition("""
{composition_text}
""")

    private static let folding: [UInt32: [UInt32]] = parseMapping("""
{folding_text}
""")

    private static let uppercase: [UInt32: [UInt32]] = parseMapping("""
{uppercase_text}
""")

    private static let sBase: UInt32 = 0xAC00
    private static let lBase: UInt32 = 0x1100
    private static let vBase: UInt32 = 0x1161
    private static let tBase: UInt32 = 0x11A7
    private static let lCount: UInt32 = 19
    private static let vCount: UInt32 = 21
    private static let tCount: UInt32 = 28
    private static let nCount: UInt32 = vCount * tCount
    private static let sCount: UInt32 = lCount * nCount

    static func nfc(_ value: String) -> String {{
        normalize(value, compatibility: false)
    }}

    static func nfkc(_ value: String) -> String {{
        normalize(value, compatibility: true)
    }}

    static func casefold(_ value: String) -> String {{
        mapScalars(value, mapping: folding)
    }}

    static func nfkcCasefold(_ value: String) -> String {{
        casefold(nfkc(value))
    }}

    static func fullUppercase(_ value: String) -> String {{
        mapScalars(value, mapping: uppercase)
    }}

    private static func parseCombining(_ data: String) -> [UInt32: UInt32] {{
        var result: [UInt32: UInt32] = [:]
        for row in data.split(separator: "\\n") {{
            let fields = row.split(separator: ";")
            precondition(fields.count == 2)
            result[UInt32(fields[0], radix: 16)!] = UInt32(fields[1])!
        }}
        return result
    }}

    private static func parseDecomposition(_ data: String) -> [UInt32: Decomposition] {{
        var result: [UInt32: Decomposition] = [:]
        for row in data.split(separator: "\\n") {{
            let fields = row.split(separator: ";")
            precondition(fields.count == 3)
            result[UInt32(fields[0], radix: 16)!] = Decomposition(
                compatibility: fields[1] == "K",
                scalars: fields[2].split(separator: ",").map {{
                    UInt32($0, radix: 16)!
                }}
            )
        }}
        return result
    }}

    private static func compositionKey(_ left: UInt32, _ right: UInt32) -> UInt64 {{
        UInt64(left) * 0x110000 + UInt64(right)
    }}

    private static func parseComposition(_ data: String) -> [UInt64: UInt32] {{
        var result: [UInt64: UInt32] = [:]
        for row in data.split(separator: "\\n") {{
            let fields = row.split(separator: ";")
            let pair = fields[0].split(separator: ",")
            precondition(fields.count == 2 && pair.count == 2)
            let left = UInt32(pair[0], radix: 16)!
            let right = UInt32(pair[1], radix: 16)!
            result[compositionKey(left, right)] = UInt32(fields[1], radix: 16)!
        }}
        return result
    }}

    private static func parseMapping(_ data: String) -> [UInt32: [UInt32]] {{
        var result: [UInt32: [UInt32]] = [:]
        for row in data.split(separator: "\\n") {{
            let fields = row.split(separator: ";")
            precondition(fields.count == 2)
            result[UInt32(fields[0], radix: 16)!] = fields[1]
                .split(separator: ",")
                .map {{ UInt32($0, radix: 16)! }}
        }}
        return result
    }}

    private static func combiningClass(_ scalar: UInt32) -> UInt32 {{
        combining[scalar] ?? 0
    }}

    private static func decomposeScalar(
        _ scalar: UInt32,
        compatibility: Bool,
        into output: inout [UInt32]
    ) {{
        if scalar >= sBase && scalar < sBase + sCount {{
            let index = scalar - sBase
            output.append(lBase + index / nCount)
            output.append(vBase + (index % nCount) / tCount)
            let trailing = tBase + index % tCount
            if trailing != tBase {{
                output.append(trailing)
            }}
            return
        }}
        guard let entry = decomposition[scalar],
              compatibility || !entry.compatibility else {{
            output.append(scalar)
            return
        }}
        for value in entry.scalars {{
            decomposeScalar(value, compatibility: compatibility, into: &output)
        }}
    }}

    private static func canonicalOrder(_ input: [UInt32]) -> [UInt32] {{
        var ordered: [UInt32] = []
        ordered.reserveCapacity(input.count)
        for scalar in input {{
            let scalarClass = combiningClass(scalar)
            if scalarClass == 0 {{
                ordered.append(scalar)
                continue
            }}
            var index = ordered.count
            while index > 0 {{
                let previousClass = combiningClass(ordered[index - 1])
                if previousClass == 0 || previousClass <= scalarClass {{
                    break
                }}
                index -= 1
            }}
            ordered.insert(scalar, at: index)
        }}
        return ordered
    }}

    private static func composePair(_ left: UInt32, _ right: UInt32) -> UInt32? {{
        if left >= lBase && left < lBase + lCount,
           right >= vBase && right < vBase + vCount {{
            return sBase + (((left - lBase) * vCount) + right - vBase) * tCount
        }}
        if left >= sBase && left < sBase + sCount,
           (left - sBase) % tCount == 0,
           right > tBase && right < tBase + tCount {{
            return left + right - tBase
        }}
        return composition[compositionKey(left, right)]
    }}

    private static func compose(_ input: [UInt32]) -> [UInt32] {{
        guard let first = input.first else {{ return [] }}
        var output = [first]
        output.reserveCapacity(input.count)
        var starterIndex = 0
        var starter = first
        var lastClass: UInt32 = combiningClass(first) == 0 ? 0 : UInt32.max
        for scalar in input.dropFirst() {{
            let scalarClass = combiningClass(scalar)
            let composite = (lastClass == 0 || lastClass < scalarClass)
                ? composePair(starter, scalar)
                : nil
            if let composite {{
                output[starterIndex] = composite
                starter = composite
                continue
            }}
            if scalarClass == 0 {{
                starterIndex = output.count
                starter = scalar
            }}
            output.append(scalar)
            lastClass = scalarClass
        }}
        return output
    }}

    private static func string(from scalars: [UInt32]) -> String {{
        var result = String.UnicodeScalarView()
        result.reserveCapacity(scalars.count)
        for scalar in scalars {{
            guard let value = Unicode.Scalar(scalar) else {{
                preconditionFailure("invalid generated Unicode scalar")
            }}
            result.append(value)
        }}
        return String(result)
    }}

    private static func normalize(_ value: String, compatibility: Bool) -> String {{
        var decomposed: [UInt32] = []
        decomposed.reserveCapacity(value.unicodeScalars.count)
        for scalar in value.unicodeScalars {{
            decomposeScalar(scalar.value, compatibility: compatibility, into: &decomposed)
        }}
        return string(from: compose(canonicalOrder(decomposed)))
    }}

    private static func mapScalars(
        _ value: String,
        mapping: [UInt32: [UInt32]]
    ) -> String {{
        var output: [UInt32] = []
        output.reserveCapacity(value.unicodeScalars.count)
        for scalar in value.unicodeScalars {{
            if let replacement = mapping[scalar.value] {{
                output.append(contentsOf: replacement)
            }} else {{
                output.append(scalar.value)
            }}
        }}
        return string(from: output)
    }}
}}
'''


def _render_perl(
    tables: tuple[
        list[tuple[int, int]],
        list[tuple[int, bool, tuple[int, ...]]],
        list[tuple[int, int, int]],
        list[tuple[int, tuple[int, ...]]],
        list[tuple[int, tuple[int, ...]]],
    ],
) -> str:
    """Render the process-free Perl implementation from the pinned UCD rows."""
    combining, decomposition, composition, folding, uppercase = tables
    combining_text = "\n".join(f"{cp:X};{ccc}" for cp, ccc in combining)
    decomposition_text = "\n".join(
        f"{cp:X};{'K' if compat else 'C'};{','.join(f'{value:X}' for value in mapping)}"
        for cp, compat, mapping in decomposition
    )
    composition_text = "\n".join(
        f"{left:X},{right:X};{result:X}" for left, right, result in composition
    )
    folding_text = _mapping_lines(folding)
    uppercase_text = _mapping_lines(uppercase)
    hashes = ", ".join(f"{name} sha256:{digest}" for name, digest in SOURCES.items())
    header = f"""package CodingAdventures::BuildTool::TrackedArtifactUnicode17;

use strict;
use warnings;

# Generated Unicode {UNICODE_VERSION} data and algorithms.
# DO NOT EDIT. Run `python code/scripts/generate_tracked_artifact_unicode17.py`.
# Sources: {UCD_BASE}
# {hashes}
# Unicode License v3: every source and binary distribution carries the full
# notice as UNICODE-LICENSE.txt (sha256:{LICENSE_SHA256}).

# Perl's host Unicode tables move with the interpreter. These source-embedded
# rows keep validator results independent of the installed Perl version.
our $UNICODE_VERSION = '{UNICODE_VERSION}';

my $COMBINING_DATA = <<'UNICODE_COMBINING';
{combining_text}
UNICODE_COMBINING
my $DECOMPOSITION_DATA = <<'UNICODE_DECOMPOSITION';
{decomposition_text}
UNICODE_DECOMPOSITION
my $COMPOSITION_DATA = <<'UNICODE_COMPOSITION';
{composition_text}
UNICODE_COMPOSITION
my $FOLDING_DATA = <<'UNICODE_FOLDING';
{folding_text}
UNICODE_FOLDING
my $UPPERCASE_DATA = <<'UNICODE_UPPERCASE';
{uppercase_text}
UNICODE_UPPERCASE
"""
    body = r"""
my $S_BASE = 0xAC00;
my $L_BASE = 0x1100;
my $V_BASE = 0x1161;
my $T_BASE = 0x11A7;
my $L_COUNT = 19;
my $V_COUNT = 21;
my $T_COUNT = 28;
my $N_COUNT = $V_COUNT * $T_COUNT;
my $S_COUNT = $L_COUNT * $N_COUNT;

sub _data_lines {
    my ($data) = @_;
    return grep { length($_) } split /\n/, $data;
}

sub _hex_list {
    my ($value) = @_;
    return () unless length($value);
    return map { hex($_) } split /,/, $value;
}

my %COMBINING = map {
    my ($scalar, $value) = split /;/, $_, 2;
    (hex($scalar) => 0 + $value);
} _data_lines($COMBINING_DATA);

my %DECOMPOSITION = map {
    my ($scalar, $kind, $mapping) = split /;/, $_, 3;
    (hex($scalar) => [$kind eq 'K', [_hex_list($mapping)]]);
} _data_lines($DECOMPOSITION_DATA);

my %COMPOSITION = map {
    my ($pair, $result) = split /;/, $_, 2;
    my ($left, $right) = split /,/, $pair, 2;
    (hex($left) . ',' . hex($right) => hex($result));
} _data_lines($COMPOSITION_DATA);

sub _parse_mapping {
    my ($data) = @_;
    return map {
        my ($scalar, $mapping) = split /;/, $_, 2;
        (hex($scalar) => [_hex_list($mapping)]);
    } _data_lines($data);
}

my %FOLDING = _parse_mapping($FOLDING_DATA);
my %UPPERCASE = _parse_mapping($UPPERCASE_DATA);

sub _combining_class {
    my ($scalar) = @_;
    return $COMBINING{$scalar} // 0;
}

sub _decompose_scalar {
    my ($scalar, $compatibility, $output) = @_;
    if ($scalar >= $S_BASE && $scalar < $S_BASE + $S_COUNT) {
        my $index = $scalar - $S_BASE;
        push @{$output}, $L_BASE + int($index / $N_COUNT);
        push @{$output}, $V_BASE + int(($index % $N_COUNT) / $T_COUNT);
        my $trailing = $T_BASE + ($index % $T_COUNT);
        push @{$output}, $trailing unless $trailing == $T_BASE;
        return;
    }

    my $row = $DECOMPOSITION{$scalar};
    if (!defined($row) || ($row->[0] && !$compatibility)) {
        push @{$output}, $scalar;
        return;
    }
    _decompose_scalar($_, $compatibility, $output) for @{$row->[1]};
}

sub _canonical_order {
    my ($scalars) = @_;
    my $index = 0;
    while ($index < @{$scalars}) {
        if (_combining_class($scalars->[$index]) == 0) {
            ++$index;
            next;
        }
        my $ending = $index + 1;
        ++$ending while $ending < @{$scalars} && _combining_class($scalars->[$ending]) != 0;
        for my $current ($index + 1 .. $ending - 1) {
            my $value = $scalars->[$current];
            my $value_class = _combining_class($value);
            my $insertion = $current;
            while ($insertion > $index &&
                    _combining_class($scalars->[$insertion - 1]) > $value_class) {
                $scalars->[$insertion] = $scalars->[$insertion - 1];
                --$insertion;
            }
            $scalars->[$insertion] = $value;
        }
        $index = $ending;
    }
}

sub _compose_pair {
    my ($left, $right) = @_;
    if ($left >= $L_BASE && $left < $L_BASE + $L_COUNT &&
            $right >= $V_BASE && $right < $V_BASE + $V_COUNT) {
        return $S_BASE + ((($left - $L_BASE) * $V_COUNT) + $right - $V_BASE) * $T_COUNT;
    }
    if ($left >= $S_BASE && $left < $S_BASE + $S_COUNT &&
            (($left - $S_BASE) % $T_COUNT) == 0 &&
            $right > $T_BASE && $right < $T_BASE + $T_COUNT) {
        return $left + $right - $T_BASE;
    }
    return $COMPOSITION{"$left,$right"};
}

sub _normalize {
    my ($value, $compatibility) = @_;
    my @decomposed;
    _decompose_scalar($_, $compatibility, \@decomposed) for unpack('U*', $value);
    _canonical_order(\@decomposed);
    return '' unless @decomposed;

    my @output = ($decomposed[0]);
    my $starter_index = 0;
    my $starter = $decomposed[0];
    my $last_class = _combining_class($starter) == 0 ? 0 : 255;
    for my $scalar (@decomposed[1 .. $#decomposed]) {
        my $scalar_class = _combining_class($scalar);
        my $composite = ($last_class == 0 || $last_class < $scalar_class)
            ? _compose_pair($starter, $scalar)
            : undef;
        if (defined $composite) {
            $output[$starter_index] = $composite;
            $starter = $composite;
            next;
        }

        push @output, $scalar;
        if ($scalar_class == 0) {
            $starter_index = $#output;
            $starter = $scalar;
        }
        $last_class = $scalar_class;
    }
    return pack('U*', @output);
}

sub _map_scalars {
    my ($value, $table) = @_;
    my @output;
    for my $scalar (unpack('U*', $value)) {
        push @output, exists($table->{$scalar}) ? @{$table->{$scalar}} : $scalar;
    }
    return pack('U*', @output);
}

sub nfc {
    my ($value) = @_;
    return _normalize($value, 0);
}

sub nfkc {
    my ($value) = @_;
    return _normalize($value, 1);
}

sub casefold {
    my ($value) = @_;
    return _map_scalars($value, \%FOLDING);
}

sub nfkc_casefold {
    my ($value) = @_;
    return casefold(nfkc($value));
}

sub full_uppercase {
    my ($value) = @_;
    return _map_scalars($value, \%UPPERCASE);
}

1;
"""
    return header + body


def _load_generated_module(path: Path):
    spec = importlib.util.spec_from_file_location("tracked_unicode17_generated", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load generated module {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _scalars(field: str) -> str:
    return "".join(chr(int(value, 16)) for value in field.split())


def _self_check(module, sources: dict[str, str]) -> None:
    if module.UNICODE_VERSION != UNICODE_VERSION:
        raise RuntimeError("generated Unicode version drift")
    for line in sources["NormalizationTest.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload or payload.startswith("@"):
            continue
        columns = [_scalars(field.strip()) for field in payload.split(";")[:5]]
        c1, c2, c3, c4, c5 = columns
        if not (
            module.nfc(c1) == c2
            and module.nfc(c2) == c2
            and module.nfc(c3) == c2
            and module.nfc(c4) == c4
            and module.nfc(c5) == c4
            and module.nfkc(c1) == c4
            and module.nfkc(c2) == c4
            and module.nfkc(c3) == c4
            and module.nfkc(c4) == c4
            and module.nfkc(c5) == c4
        ):
            raise RuntimeError(f"normalization self-check failed: {line}")
    for line in sources["CaseFolding.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload:
            continue
        fields = [field.strip() for field in payload.split(";")]
        if fields[1] not in {"C", "F"}:
            continue
        source = chr(int(fields[0], 16))
        expected = _scalars(fields[2])
        if module.casefold(source) != expected:
            raise RuntimeError(f"case-fold self-check failed: {line}")
    uppercase: dict[int, tuple[int, ...]] = {}
    for line in sources["UnicodeData.txt"].splitlines():
        fields = line.split(";")
        if fields[12]:
            uppercase[int(fields[0], 16)] = (int(fields[12], 16),)
    for line in sources["SpecialCasing.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload:
            continue
        fields = [field.strip() for field in payload.split(";")]
        if fields[4]:
            continue
        uppercase[int(fields[0], 16)] = tuple(
            int(value, 16) for value in fields[3].split()
        )
    for scalar, mapping in uppercase.items():
        source = chr(scalar)
        expected = "".join(chr(value) for value in mapping)
        if module.full_uppercase(source) != expected:
            raise RuntimeError(f"full-uppercase self-check failed: U+{scalar:04X}")
    outlined = "".join(
        chr(0x1CCD6 + ord(character) - ord("A")) if character != "_" else "_"
        for character in "NODE_MODULES"
    )
    if module.nfkc_casefold(outlined) != "node_modules":
        raise RuntimeError("Unicode 17 outlined-letter sentinel failed")
    if module.nfc(chr(0x105D2) + "\u0307") != chr(0x105C9):
        raise RuntimeError("Unicode 17 Todhri composition sentinel failed")


def _typescript_self_check_payload(module, sources: dict[str, str]) -> dict:
    normalization: list[list[str]] = []
    for line in sources["NormalizationTest.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload or payload.startswith("@"):
            continue
        normalization.append(
            [_scalars(field.strip()) for field in payload.split(";")[:5]]
        )

    folding: list[list[str]] = []
    for line in sources["CaseFolding.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload:
            continue
        fields = [field.strip() for field in payload.split(";")]
        if fields[1] not in {"C", "F"}:
            continue
        source = chr(int(fields[0], 16))
        folding.append([source, _scalars(fields[2]), module.nfkc_casefold(source)])

    uppercase: dict[int, tuple[int, ...]] = {}
    for line in sources["UnicodeData.txt"].splitlines():
        fields = line.split(";")
        if fields[12]:
            uppercase[int(fields[0], 16)] = (int(fields[12], 16),)
    for line in sources["SpecialCasing.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload:
            continue
        fields = [field.strip() for field in payload.split(";")]
        if fields[4]:
            continue
        uppercase[int(fields[0], 16)] = tuple(
            int(value, 16) for value in fields[3].split()
        )

    return {
        "unicodeVersion": UNICODE_VERSION,
        "normalization": normalization,
        "folding": folding,
        "uppercase": [
            [chr(scalar), "".join(chr(value) for value in mapping)]
            for scalar, mapping in sorted(uppercase.items())
        ],
    }


_TYPESCRIPT_SELF_CHECK = r"""import { readFileSync } from "node:fs";
import {
  UNICODE_VERSION,
  casefold,
  fullUppercase,
  nfc,
  nfkc,
  nfkcCasefold,
} from "./tracked-artifact-unicode17.ts";

type Payload = {
  unicodeVersion: string;
  normalization: string[][];
  folding: string[][];
  uppercase: string[][];
};

const payload = JSON.parse(readFileSync(0, "utf8")) as Payload;
const fail = (kind: string, index: number): never => {
  throw new Error(`${kind} TypeScript self-check failed at vector ${index}`);
};

if (UNICODE_VERSION !== payload.unicodeVersion) {
  throw new Error("generated TypeScript Unicode version drift");
}
for (const [index, row] of payload.normalization.entries()) {
  const [c1, c2, c3, c4, c5] = row;
  if (
    nfc(c1) !== c2 || nfc(c2) !== c2 || nfc(c3) !== c2 ||
    nfc(c4) !== c4 || nfc(c5) !== c4 || nfkc(c1) !== c4 ||
    nfkc(c2) !== c4 || nfkc(c3) !== c4 || nfkc(c4) !== c4 ||
    nfkc(c5) !== c4
  ) fail("normalization", index);
}
for (const [index, row] of payload.folding.entries()) {
  const [source, expectedFold, expectedNfkcFold] = row;
  if (casefold(source) !== expectedFold) fail("case-fold", index);
  if (nfkcCasefold(source) !== expectedNfkcFold) fail("NFKC-case-fold", index);
}
for (const [index, row] of payload.uppercase.entries()) {
  if (fullUppercase(row[0]) !== row[1]) fail("full-uppercase", index);
}

const outlined = "\u{1CCE3}\u{1CCE4}\u{1CCD9}\u{1CCDA}_\u{1CCE2}\u{1CCE4}\u{1CCD9}\u{1CCEA}\u{1CCE1}\u{1CCDA}\u{1CCE8}";
if (nfkcCasefold(outlined) !== "node_modules") {
  throw new Error("Unicode 17 outlined-letter TypeScript sentinel failed");
}
if (nfc("\u{105D2}\u0307") !== "\u{105C9}") {
  throw new Error("Unicode 17 Todhri TypeScript sentinel failed");
}
process.stdout.write("ok\n");
"""


def _self_check_typescript(
    root: Path,
    typescript_output: str,
    sources: dict[str, str],
    python_module,
) -> None:
    node = shutil.which("node")
    tsx_cli = root / "code/programs/typescript/build-tool/node_modules/tsx/dist/cli.mjs"
    if node is None or not tsx_cli.is_file():
        raise RuntimeError(
            "TypeScript Unicode self-check requires Node.js and the pinned build-tool "
            "dependencies; run `npm ci` in code/programs/typescript/build-tool"
        )

    with tempfile.TemporaryDirectory(prefix="unicode17-typescript-check-") as temporary:
        temporary_path = Path(temporary)
        generated_path = temporary_path / "tracked-artifact-unicode17.ts"
        runner_path = temporary_path / "self-check.ts"
        generated_path.write_text(typescript_output, encoding="utf-8", newline="\n")
        runner_path.write_text(_TYPESCRIPT_SELF_CHECK, encoding="utf-8", newline="\n")
        result = subprocess.run(
            [node, str(tsx_cli), str(runner_path)],
            cwd=temporary_path,
            input=json.dumps(
                _typescript_self_check_payload(python_module, sources),
                ensure_ascii=True,
                separators=(",", ":"),
            ),
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=180,
            check=False,
        )
    if result.returncode != 0 or result.stdout != "ok\n":
        detail = result.stderr.strip() or result.stdout.strip() or "no diagnostic"
        raise RuntimeError(f"generated TypeScript Unicode self-check failed: {detail}")


_RUBY_SELF_CHECK = r"""# frozen_string_literal: true

require "json"
require_relative "tracked_artifact_unicode17"

unicode = BuildTool::TrackedArtifactUnicode17
payload = JSON.parse($stdin.read)
fail_vector = lambda do |kind, index|
  raise "#{kind} Ruby self-check failed at vector #{index}"
end

raise "generated Ruby Unicode version drift" unless unicode::UNICODE_VERSION == payload.fetch("unicodeVersion")

payload.fetch("normalization").each_with_index do |row, index|
  c1, c2, c3, c4, c5 = row
  valid = unicode.nfc(c1) == c2 && unicode.nfc(c2) == c2 &&
          unicode.nfc(c3) == c2 && unicode.nfc(c4) == c4 &&
          unicode.nfc(c5) == c4 && unicode.nfkc(c1) == c4 &&
          unicode.nfkc(c2) == c4 && unicode.nfkc(c3) == c4 &&
          unicode.nfkc(c4) == c4 && unicode.nfkc(c5) == c4
  fail_vector.call("normalization", index) unless valid
end

payload.fetch("folding").each_with_index do |row, index|
  source, expected_fold, expected_nfkc_fold = row
  fail_vector.call("case-fold", index) unless unicode.casefold(source) == expected_fold
  unless unicode.nfkc_casefold(source) == expected_nfkc_fold
    fail_vector.call("NFKC-case-fold", index)
  end
end

payload.fetch("uppercase").each_with_index do |row, index|
  fail_vector.call("full-uppercase", index) unless unicode.full_uppercase(row[0]) == row[1]
end

outlined = "\u{1CCE3}\u{1CCE4}\u{1CCD9}\u{1CCDA}_\u{1CCE2}\u{1CCE4}\u{1CCD9}\u{1CCEA}\u{1CCE1}\u{1CCDA}\u{1CCE8}"
unless unicode.nfkc_casefold(outlined) == "node_modules"
  raise "Unicode 17 outlined-letter Ruby sentinel failed"
end
unless unicode.nfc("\u{105D2}\u0307") == "\u{105C9}"
  raise "Unicode 17 Todhri Ruby sentinel failed"
end

$stdout.write("ok\n")
"""


def _self_check_ruby(
    root: Path,
    ruby_output: str,
    sources: dict[str, str],
    python_module,
) -> None:
    del root  # Kept parallel with the TypeScript self-check call signature.
    ruby = shutil.which("ruby")
    if ruby is None:
        raise RuntimeError("Ruby Unicode self-check requires Ruby on PATH")

    with tempfile.TemporaryDirectory(prefix="unicode17-ruby-check-") as temporary:
        temporary_path = Path(temporary)
        generated_path = temporary_path / "tracked_artifact_unicode17.rb"
        runner_path = temporary_path / "self_check.rb"
        generated_path.write_text(ruby_output, encoding="utf-8", newline="\n")
        runner_path.write_text(_RUBY_SELF_CHECK, encoding="utf-8", newline="\n")
        result = subprocess.run(
            [ruby, str(runner_path)],
            cwd=temporary_path,
            input=json.dumps(
                _typescript_self_check_payload(python_module, sources),
                ensure_ascii=True,
                separators=(",", ":"),
            ),
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=180,
            check=False,
        )
    if result.returncode != 0 or result.stdout != "ok\n":
        detail = result.stderr.strip() or result.stdout.strip() or "no diagnostic"
        raise RuntimeError(f"generated Ruby Unicode self-check failed: {detail}")


_ELIXIR_SELF_CHECK = r"""Code.compiler_options(ignore_module_conflict: true)
Code.require_file("tracked_artifact_unicode17.ex", __DIR__)

unicode = BuildTool.TrackedArtifactUnicode17
payload = IO.read(:stdio, :eof) |> :json.decode()
fail_vector = fn kind, index -> raise "#{kind} Elixir self-check failed at vector #{index}" end

unless unicode.unicode_version() == payload["unicodeVersion"] do
  raise "generated Elixir Unicode version drift"
end

payload["normalization"]
|> Enum.with_index()
|> Enum.each(fn {[c1, c2, c3, c4, c5], index} ->
  valid =
    unicode.nfc(c1) == c2 and unicode.nfc(c2) == c2 and
      unicode.nfc(c3) == c2 and unicode.nfc(c4) == c4 and
      unicode.nfc(c5) == c4 and unicode.nfkc(c1) == c4 and
      unicode.nfkc(c2) == c4 and unicode.nfkc(c3) == c4 and
      unicode.nfkc(c4) == c4 and unicode.nfkc(c5) == c4

  unless valid, do: fail_vector.("normalization", index)
end)

payload["folding"]
|> Enum.with_index()
|> Enum.each(fn {[source, expected_fold, expected_nfkc_fold], index} ->
  unless unicode.casefold(source) == expected_fold, do: fail_vector.("case-fold", index)

  unless unicode.nfkc_casefold(source) == expected_nfkc_fold,
    do: fail_vector.("NFKC-case-fold", index)
end)

payload["uppercase"]
|> Enum.with_index()
|> Enum.each(fn {[source, expected], index} ->
  unless unicode.full_uppercase(source) == expected,
    do: fail_vector.("full-uppercase", index)
end)

outlined = "\u{1CCE3}\u{1CCE4}\u{1CCD9}\u{1CCDA}_\u{1CCE2}\u{1CCE4}\u{1CCD9}\u{1CCEA}\u{1CCE1}\u{1CCDA}\u{1CCE8}"

unless unicode.nfkc_casefold(outlined) == "node_modules" do
  raise "Unicode 17 outlined-letter Elixir sentinel failed"
end

unless unicode.nfc("\u{105D2}\u0307") == "\u{105C9}" do
  raise "Unicode 17 Todhri Elixir sentinel failed"
end

IO.write("ok\n")
"""


def _self_check_elixir(
    root: Path,
    elixir_output: str,
    sources: dict[str, str],
    python_module,
) -> None:
    elixir = shutil.which("elixir")
    if elixir is None:
        raise RuntimeError("Elixir Unicode self-check requires Elixir on PATH")

    del root  # Kept parallel with the TypeScript self-check call signature.
    with tempfile.TemporaryDirectory(prefix="unicode17-elixir-check-") as temporary:
        temporary_path = Path(temporary)
        generated_path = temporary_path / "tracked_artifact_unicode17.ex"
        runner_path = temporary_path / "self_check.exs"
        generated_path.write_text(elixir_output, encoding="utf-8", newline="\n")
        runner_path.write_text(_ELIXIR_SELF_CHECK, encoding="utf-8", newline="\n")
        result = subprocess.run(
            [elixir, str(runner_path)],
            cwd=temporary_path,
            input=json.dumps(
                _typescript_self_check_payload(python_module, sources),
                ensure_ascii=True,
                separators=(",", ":"),
            ),
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=180,
            check=False,
        )
    if result.returncode != 0 or result.stdout != "ok\n":
        detail = result.stderr.strip() or result.stdout.strip() or "no diagnostic"
        raise RuntimeError(f"generated Elixir Unicode self-check failed: {detail}")


def _lua_scalar_field(value: str) -> str:
    return ",".join(f"{ord(character):X}" for character in value)


def _lua_self_check_payload(module, sources: dict[str, str]) -> str:
    lines = [f"V;{UNICODE_VERSION}"]
    for line in sources["NormalizationTest.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload or payload.startswith("@"):
            continue
        columns = [_scalars(field.strip()) for field in payload.split(";")[:5]]
        lines.append("N;" + ";".join(_lua_scalar_field(value) for value in columns))

    for line in sources["CaseFolding.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload:
            continue
        fields = [field.strip() for field in payload.split(";")]
        if fields[1] not in {"C", "F"}:
            continue
        source = chr(int(fields[0], 16))
        values = (source, _scalars(fields[2]), module.nfkc_casefold(source))
        lines.append("F;" + ";".join(_lua_scalar_field(value) for value in values))

    uppercase: dict[int, tuple[int, ...]] = {}
    for line in sources["UnicodeData.txt"].splitlines():
        fields = line.split(";")
        if fields[12]:
            uppercase[int(fields[0], 16)] = (int(fields[12], 16),)
    for line in sources["SpecialCasing.txt"].splitlines():
        payload = line.split("#", 1)[0].strip()
        if not payload:
            continue
        fields = [field.strip() for field in payload.split(";")]
        if fields[4]:
            continue
        uppercase[int(fields[0], 16)] = tuple(
            int(value, 16) for value in fields[3].split()
        )
    for scalar, mapping in sorted(uppercase.items()):
        source = chr(scalar)
        expected = "".join(chr(value) for value in mapping)
        lines.append(f"U;{_lua_scalar_field(source)};{_lua_scalar_field(expected)}")
    return "\n".join(lines) + "\n"


_LUA_SELF_CHECK = r"""local unicode = dofile("tracked_artifact_unicode17.lua")

local function split(value, separator)
    local fields = {}
    local start = 1
    while true do
        local position = value:find(separator, start, true)
        if position == nil then
            fields[#fields + 1] = value:sub(start)
            return fields
        end
        fields[#fields + 1] = value:sub(start, position - 1)
        start = position + #separator
    end
end

local function from_scalar_field(value)
    local chunks = {}
    if value == "" then return "" end
    for scalar in value:gmatch("[^,]+") do
        chunks[#chunks + 1] = utf8.char(assert(tonumber(scalar, 16)))
    end
    return table.concat(chunks)
end

local counts = {N = 0, F = 0, U = 0}
local saw_version = false
for line in io.lines() do
    local fields = split(line, ";")
    local kind = fields[1]
    if kind == "V" then
        assert(fields[2] == unicode.UNICODE_VERSION, "generated Lua Unicode version drift")
        saw_version = true
    elseif kind == "N" then
        counts.N = counts.N + 1
        local c1, c2, c3, c4, c5 =
            from_scalar_field(fields[2]), from_scalar_field(fields[3]),
            from_scalar_field(fields[4]), from_scalar_field(fields[5]),
            from_scalar_field(fields[6])
        local valid = unicode.nfc(c1) == c2 and unicode.nfc(c2) == c2 and
            unicode.nfc(c3) == c2 and unicode.nfc(c4) == c4 and
            unicode.nfc(c5) == c4 and unicode.nfkc(c1) == c4 and
            unicode.nfkc(c2) == c4 and unicode.nfkc(c3) == c4 and
            unicode.nfkc(c4) == c4 and unicode.nfkc(c5) == c4
        assert(valid, "normalization Lua self-check failed at vector " .. counts.N)
    elseif kind == "F" then
        counts.F = counts.F + 1
        local source = from_scalar_field(fields[2])
        assert(
            unicode.casefold(source) == from_scalar_field(fields[3]),
            "case-fold Lua self-check failed at vector " .. counts.F
        )
        assert(
            unicode.nfkc_casefold(source) == from_scalar_field(fields[4]),
            "NFKC-case-fold Lua self-check failed at vector " .. counts.F
        )
    elseif kind == "U" then
        counts.U = counts.U + 1
        assert(
            unicode.full_uppercase(from_scalar_field(fields[2])) ==
                from_scalar_field(fields[3]),
            "full-uppercase Lua self-check failed at vector " .. counts.U
        )
    else
        error("unknown Lua self-check record")
    end
end
assert(saw_version, "missing generated Lua Unicode version")

local outlined = utf8.char(
    0x1CCE3, 0x1CCE4, 0x1CCD9, 0x1CCDA, 0x5F, 0x1CCE2,
    0x1CCE4, 0x1CCD9, 0x1CCEA, 0x1CCE1, 0x1CCDA, 0x1CCE8
)
assert(
    unicode.nfkc_casefold(outlined) == "node_modules",
    "Unicode 17 outlined-letter Lua sentinel failed"
)
assert(
    unicode.nfc(utf8.char(0x105D2, 0x0307)) == utf8.char(0x105C9),
    "Unicode 17 Todhri Lua sentinel failed"
)
io.write("ok\n")
"""


_PERL_SELF_CHECK = r"""use strict;
use warnings;
use CodingAdventures::BuildTool::TrackedArtifactUnicode17 ();

binmode STDIN, ':raw';
binmode STDOUT, ':raw';
binmode STDERR, ':raw';

sub from_scalar_field {
    my ($value) = @_;
    return '' unless length($value);
    return pack('U*', map { hex($_) } split /,/, $value);
}

my %counts = (N => 0, F => 0, U => 0);
my $saw_version = 0;
while (my $line = <STDIN>) {
    $line =~ s/\r?\n\z//;
    my @fields = split /;/, $line, -1;
    my $kind = shift @fields;
    if ($kind eq 'V') {
        die "generated Perl Unicode version drift\n"
            unless $fields[0] eq $CodingAdventures::BuildTool::TrackedArtifactUnicode17::UNICODE_VERSION;
        $saw_version = 1;
    }
    elsif ($kind eq 'N') {
        ++$counts{N};
        my ($c1, $c2, $c3, $c4, $c5) = map { from_scalar_field($_) } @fields;
        my $valid =
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfc($c1) eq $c2 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfc($c2) eq $c2 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfc($c3) eq $c2 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfc($c4) eq $c4 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfc($c5) eq $c4 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfkc($c1) eq $c4 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfkc($c2) eq $c4 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfkc($c3) eq $c4 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfkc($c4) eq $c4 &&
            CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfkc($c5) eq $c4;
        die "normalization Perl self-check failed at vector $counts{N}\n" unless $valid;
    }
    elsif ($kind eq 'F') {
        ++$counts{F};
        my $source = from_scalar_field($fields[0]);
        die "case-fold Perl self-check failed at vector $counts{F}\n"
            unless CodingAdventures::BuildTool::TrackedArtifactUnicode17::casefold($source)
                eq from_scalar_field($fields[1]);
        die "NFKC-case-fold Perl self-check failed at vector $counts{F}\n"
            unless CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfkc_casefold($source)
                eq from_scalar_field($fields[2]);
    }
    elsif ($kind eq 'U') {
        ++$counts{U};
        die "full-uppercase Perl self-check failed at vector $counts{U}\n"
            unless CodingAdventures::BuildTool::TrackedArtifactUnicode17::full_uppercase(
                from_scalar_field($fields[0])
            ) eq from_scalar_field($fields[1]);
    }
    else {
        die "unknown Perl self-check record\n";
    }
}
die "missing generated Perl Unicode version\n" unless $saw_version;

my $outlined = pack(
    'U*',
    0x1CCE3, 0x1CCE4, 0x1CCD9, 0x1CCDA, 0x5F, 0x1CCE2,
    0x1CCE4, 0x1CCD9, 0x1CCEA, 0x1CCE1, 0x1CCDA, 0x1CCE8,
);
die "Unicode 17 outlined-letter Perl sentinel failed\n"
    unless CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfkc_casefold($outlined)
        eq 'node_modules';
die "Unicode 17 Todhri Perl sentinel failed\n"
    unless CodingAdventures::BuildTool::TrackedArtifactUnicode17::nfc(
        pack('U*', 0x105D2, 0x0307)
    ) eq pack('U*', 0x105C9);
print "ok\n";
"""


_HASKELL_SELF_CHECK = r"""module Main (main) where

import Control.Monad (foldM, unless)
import Data.Char (chr)
import Numeric (readHex)
import qualified TrackedArtifactUnicode17 as Unicode

splitOn :: Char -> String -> [String]
splitOn delimiter = go
  where
    go value =
        case break (== delimiter) value of
            (field, []) -> [field]
            (field, _ : rest) -> field : go rest

fromHex :: String -> Int
fromHex value =
    case readHex value of
        [(scalar, "")] -> scalar
        _ -> error "invalid generated Haskell scalar"

fromScalarField :: String -> String
fromScalarField "" = ""
fromScalarField value = map (chr . fromHex) (splitOn ',' value)

require :: Bool -> String -> IO ()
require condition message = unless condition (ioError (userError message))

checkRecord :: (Int, Int, Int, Bool) -> String -> IO (Int, Int, Int, Bool)
checkRecord counts@(normalizationCount, foldingCount, uppercaseCount, sawVersion) line =
    case splitOn ';' line of
        "V" : version : _ -> do
            require (version == Unicode.unicodeVersion) "generated Haskell Unicode version drift"
            pure (normalizationCount, foldingCount, uppercaseCount, True)
        "N" : rawValues -> do
            let values = map fromScalarField rawValues
                next = normalizationCount + 1
            case values of
                [c1, c2, c3, c4, c5] ->
                    require
                        ( Unicode.nfc c1 == c2
                            && Unicode.nfc c2 == c2
                            && Unicode.nfc c3 == c2
                            && Unicode.nfc c4 == c4
                            && Unicode.nfc c5 == c4
                            && Unicode.nfkc c1 == c4
                            && Unicode.nfkc c2 == c4
                            && Unicode.nfkc c3 == c4
                            && Unicode.nfkc c4 == c4
                            && Unicode.nfkc c5 == c4
                        )
                        ("normalization Haskell self-check failed at vector " ++ show next)
                _ -> ioError (userError "invalid generated Haskell normalization record")
            pure (next, foldingCount, uppercaseCount, sawVersion)
        "F" : source : expectedFold : expectedNfkcFold : _ -> do
            let next = foldingCount + 1
                decoded = fromScalarField source
            require
                (Unicode.casefold decoded == fromScalarField expectedFold)
                ("case-fold Haskell self-check failed at vector " ++ show next)
            require
                (Unicode.nfkcCasefold decoded == fromScalarField expectedNfkcFold)
                ("NFKC-case-fold Haskell self-check failed at vector " ++ show next)
            pure (normalizationCount, next, uppercaseCount, sawVersion)
        "U" : source : expected : _ -> do
            let next = uppercaseCount + 1
            require
                (Unicode.fullUppercase (fromScalarField source) == fromScalarField expected)
                ("full-uppercase Haskell self-check failed at vector " ++ show next)
            pure (normalizationCount, foldingCount, next, sawVersion)
        _ -> ioError (userError "unknown Haskell self-check record")

main :: IO ()
main = do
    input <- getContents
    (_, _, _, sawVersion) <- foldM checkRecord (0, 0, 0, False) (lines input)
    require sawVersion "missing generated Haskell Unicode version"
    let outlined =
            map chr
                [ 0x1CCE3, 0x1CCE4, 0x1CCD9, 0x1CCDA, 0x5F, 0x1CCE2
                , 0x1CCE4, 0x1CCD9, 0x1CCEA, 0x1CCE1, 0x1CCDA, 0x1CCE8
                ]
    require
        (Unicode.nfkcCasefold outlined == "node_modules")
        "Unicode 17 outlined-letter Haskell sentinel failed"
    require
        (Unicode.nfc (map chr [0x105D2, 0x0307]) == map chr [0x105C9])
        "Unicode 17 Todhri Haskell sentinel failed"
    putStrLn "ok"
"""


_SWIFT_SELF_CHECK = r"""struct SelfCheckFailure: Error, CustomStringConvertible {
    let description: String
}

func require(_ condition: Bool, _ message: String) throws {
    if !condition {
        throw SelfCheckFailure(description: message)
    }
}

func scalarEqual(_ left: String, _ right: String) -> Bool {
    left.unicodeScalars.elementsEqual(
        right.unicodeScalars,
        by: { $0.value == $1.value }
    )
}

func fromScalarField(_ field: Substring) throws -> String {
    var scalars: [UInt32] = []
    if !field.isEmpty {
        for token in field.split(separator: ",") {
            guard let scalar = UInt32(token, radix: 16),
                  Unicode.Scalar(scalar) != nil else {
                throw SelfCheckFailure(description: "invalid generated Swift scalar")
            }
            scalars.append(scalar)
        }
    }
    var result = String.UnicodeScalarView()
    result.reserveCapacity(scalars.count)
    for scalar in scalars {
        result.append(Unicode.Scalar(scalar)!)
    }
    return String(result)
}

enum SelfCheck {
    static func run() throws {
        var normalizationCount = 0
        var foldingCount = 0
        var uppercaseCount = 0
        var sawVersion = false

        while let line = readLine(strippingNewline: true) {
            let fields = line.split(separator: ";", omittingEmptySubsequences: false)
            guard let kind = fields.first else {
                throw SelfCheckFailure(description: "empty Swift self-check record")
            }
            switch kind {
            case "V":
                try require(
                    fields.count == 2 && fields[1] == TrackedArtifactUnicode17.unicodeVersion,
                    "generated Swift Unicode version drift"
                )
                sawVersion = true
            case "N":
                normalizationCount += 1
                try require(fields.count == 6, "invalid Swift normalization record")
                let c1 = try fromScalarField(fields[1])
                let c2 = try fromScalarField(fields[2])
                let c3 = try fromScalarField(fields[3])
                let c4 = try fromScalarField(fields[4])
                let c5 = try fromScalarField(fields[5])
                try require(
                    scalarEqual(TrackedArtifactUnicode17.nfc(c1), c2)
                        && scalarEqual(TrackedArtifactUnicode17.nfc(c2), c2)
                        && scalarEqual(TrackedArtifactUnicode17.nfc(c3), c2)
                        && scalarEqual(TrackedArtifactUnicode17.nfc(c4), c4)
                        && scalarEqual(TrackedArtifactUnicode17.nfc(c5), c4)
                        && scalarEqual(TrackedArtifactUnicode17.nfkc(c1), c4)
                        && scalarEqual(TrackedArtifactUnicode17.nfkc(c2), c4)
                        && scalarEqual(TrackedArtifactUnicode17.nfkc(c3), c4)
                        && scalarEqual(TrackedArtifactUnicode17.nfkc(c4), c4)
                        && scalarEqual(TrackedArtifactUnicode17.nfkc(c5), c4),
                    "normalization Swift self-check failed at vector \(normalizationCount)"
                )
            case "F":
                foldingCount += 1
                try require(fields.count == 4, "invalid Swift folding record")
                let source = try fromScalarField(fields[1])
                try require(
                    scalarEqual(
                        TrackedArtifactUnicode17.casefold(source),
                        try fromScalarField(fields[2])
                    ),
                    "case-fold Swift self-check failed at vector \(foldingCount)"
                )
                try require(
                    scalarEqual(
                        TrackedArtifactUnicode17.nfkcCasefold(source),
                        try fromScalarField(fields[3])
                    ),
                    "NFKC-case-fold Swift self-check failed at vector \(foldingCount)"
                )
            case "U":
                uppercaseCount += 1
                try require(fields.count == 3, "invalid Swift uppercase record")
                try require(
                    scalarEqual(
                        TrackedArtifactUnicode17.fullUppercase(
                            try fromScalarField(fields[1])
                        ),
                        try fromScalarField(fields[2])
                    ),
                    "full-uppercase Swift self-check failed at vector \(uppercaseCount)"
                )
            default:
                throw SelfCheckFailure(description: "unknown Swift self-check record")
            }
        }

        try require(sawVersion, "missing generated Swift Unicode version")
        try require(normalizationCount > 0, "missing Swift normalization vectors")
        try require(foldingCount > 0, "missing Swift folding vectors")
        try require(uppercaseCount > 0, "missing Swift uppercase vectors")
        let outlined = try fromScalarField(
            "1CCE3,1CCE4,1CCD9,1CCDA,5F,1CCE2,1CCE4,1CCD9,1CCEA,1CCE1,1CCDA,1CCE8"
        )
        try require(
            scalarEqual(
                TrackedArtifactUnicode17.nfkcCasefold(outlined),
                "node_modules"
            ),
            "Unicode 17 outlined-letter Swift sentinel failed"
        )
        try require(
            scalarEqual(
                TrackedArtifactUnicode17.nfc(try fromScalarField("105D2,307")),
                try fromScalarField("105C9")
            ),
            "Unicode 17 Todhri Swift sentinel failed"
        )
        print("ok")
    }
}

try SelfCheck.run()
"""


_DART_SELF_CHECK = r"""import 'dart:convert';
import 'dart:io';

import 'tracked_artifact_unicode17.dart';

Never fail(String message) => throw StateError(message);

String fromScalarField(String field) => field.isEmpty
    ? ''
    : String.fromCharCodes(field.split(',').map((value) => int.parse(value, radix: 16)));

Future<void> main() async {
  var normalizationCount = 0;
  var foldingCount = 0;
  var uppercaseCount = 0;
  var sawVersion = false;
  await for (final line in stdin.transform(utf8.decoder).transform(const LineSplitter())) {
    final fields = line.split(';');
    switch (fields.first) {
      case 'V':
        if (fields.length != 2 || fields[1] != TrackedArtifactUnicode17.unicodeVersion) {
          fail('generated Dart Unicode version drift');
        }
        sawVersion = true;
      case 'N':
        normalizationCount++;
        if (fields.length != 6) fail('invalid Dart normalization record');
        final c1 = fromScalarField(fields[1]);
        final c2 = fromScalarField(fields[2]);
        final c3 = fromScalarField(fields[3]);
        final c4 = fromScalarField(fields[4]);
        final c5 = fromScalarField(fields[5]);
        if (TrackedArtifactUnicode17.nfc(c1) != c2 ||
            TrackedArtifactUnicode17.nfc(c2) != c2 ||
            TrackedArtifactUnicode17.nfc(c3) != c2 ||
            TrackedArtifactUnicode17.nfc(c4) != c4 ||
            TrackedArtifactUnicode17.nfc(c5) != c4 ||
            TrackedArtifactUnicode17.nfkc(c1) != c4 ||
            TrackedArtifactUnicode17.nfkc(c2) != c4 ||
            TrackedArtifactUnicode17.nfkc(c3) != c4 ||
            TrackedArtifactUnicode17.nfkc(c4) != c4 ||
            TrackedArtifactUnicode17.nfkc(c5) != c4) {
          fail('normalization Dart self-check failed at vector $normalizationCount');
        }
      case 'F':
        foldingCount++;
        if (fields.length != 4) fail('invalid Dart folding record');
        final source = fromScalarField(fields[1]);
        if (TrackedArtifactUnicode17.casefold(source) != fromScalarField(fields[2])) {
          fail('case-fold Dart self-check failed at vector $foldingCount');
        }
        if (TrackedArtifactUnicode17.nfkcCasefold(source) != fromScalarField(fields[3])) {
          fail('NFKC-case-fold Dart self-check failed at vector $foldingCount');
        }
      case 'U':
        uppercaseCount++;
        if (fields.length != 3 ||
            TrackedArtifactUnicode17.fullUppercase(fromScalarField(fields[1])) != fromScalarField(fields[2])) {
          fail('full-uppercase Dart self-check failed at vector $uppercaseCount');
        }
      default:
        fail('unknown Dart self-check record');
    }
  }
  if (!sawVersion || normalizationCount == 0 || foldingCount == 0 || uppercaseCount == 0) {
    fail('missing generated Dart Unicode vectors');
  }
  final outlined = fromScalarField('1CCE3,1CCE4,1CCD9,1CCDA,5F,1CCE2,1CCE4,1CCD9,1CCEA,1CCE1,1CCDA,1CCE8');
  if (TrackedArtifactUnicode17.nfkcCasefold(outlined) != 'node_modules') {
    fail('Unicode 17 outlined-letter Dart sentinel failed');
  }
  if (TrackedArtifactUnicode17.nfc(fromScalarField('105D2,307')) != fromScalarField('105C9')) {
    fail('Unicode 17 Todhri Dart sentinel failed');
  }
  stdout.write('ok\n');
}
"""


_LUA_OUTPUT_LIMIT = 8192
_WINDOWS_CREATE_SUSPENDED = 0x00000004
_WINDOWS_JOB_OBJECT_EXTENDED_LIMIT_INFORMATION = 9
_WINDOWS_JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x00002000


def _create_windows_kill_on_close_job(process: subprocess.Popen) -> int:
    """Contain a Windows child and all descendants in a kill-on-close job."""
    from ctypes import wintypes

    class _IoCounters(ctypes.Structure):
        _fields_ = [
            ("ReadOperationCount", ctypes.c_ulonglong),
            ("WriteOperationCount", ctypes.c_ulonglong),
            ("OtherOperationCount", ctypes.c_ulonglong),
            ("ReadTransferCount", ctypes.c_ulonglong),
            ("WriteTransferCount", ctypes.c_ulonglong),
            ("OtherTransferCount", ctypes.c_ulonglong),
        ]

    class _BasicLimitInformation(ctypes.Structure):
        _fields_ = [
            ("PerProcessUserTimeLimit", ctypes.c_longlong),
            ("PerJobUserTimeLimit", ctypes.c_longlong),
            ("LimitFlags", wintypes.DWORD),
            ("MinimumWorkingSetSize", ctypes.c_size_t),
            ("MaximumWorkingSetSize", ctypes.c_size_t),
            ("ActiveProcessLimit", wintypes.DWORD),
            ("Affinity", ctypes.c_size_t),
            ("PriorityClass", wintypes.DWORD),
            ("SchedulingClass", wintypes.DWORD),
        ]

    class _ExtendedLimitInformation(ctypes.Structure):
        _fields_ = [
            ("BasicLimitInformation", _BasicLimitInformation),
            ("IoInfo", _IoCounters),
            ("ProcessMemoryLimit", ctypes.c_size_t),
            ("JobMemoryLimit", ctypes.c_size_t),
            ("PeakProcessMemoryUsed", ctypes.c_size_t),
            ("PeakJobMemoryUsed", ctypes.c_size_t),
        ]

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateJobObjectW.argtypes = (wintypes.LPVOID, wintypes.LPCWSTR)
    kernel32.CreateJobObjectW.restype = wintypes.HANDLE
    kernel32.SetInformationJobObject.argtypes = (
        wintypes.HANDLE,
        ctypes.c_int,
        wintypes.LPVOID,
        wintypes.DWORD,
    )
    kernel32.SetInformationJobObject.restype = wintypes.BOOL
    kernel32.AssignProcessToJobObject.argtypes = (wintypes.HANDLE, wintypes.HANDLE)
    kernel32.AssignProcessToJobObject.restype = wintypes.BOOL
    kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel32.CloseHandle.restype = wintypes.BOOL

    job = kernel32.CreateJobObjectW(None, None)
    if not job:
        raise ctypes.WinError(ctypes.get_last_error())
    information = _ExtendedLimitInformation()
    information.BasicLimitInformation.LimitFlags = (
        _WINDOWS_JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    )
    if not kernel32.SetInformationJobObject(
        job,
        _WINDOWS_JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
        ctypes.byref(information),
        ctypes.sizeof(information),
    ):
        error = ctypes.WinError(ctypes.get_last_error())
        kernel32.CloseHandle(job)
        raise error
    process_handle = wintypes.HANDLE(int(process._handle))
    if not kernel32.AssignProcessToJobObject(job, process_handle):
        error = ctypes.WinError(ctypes.get_last_error())
        kernel32.CloseHandle(job)
        process.kill()
        raise error
    return int(job)


def _resume_windows_process(process_id: int) -> None:
    """Resume the one thread of a just-created suspended Windows process."""
    from ctypes import wintypes

    class _ThreadEntry32(ctypes.Structure):
        _fields_ = [
            ("dwSize", wintypes.DWORD),
            ("cntUsage", wintypes.DWORD),
            ("th32ThreadID", wintypes.DWORD),
            ("th32OwnerProcessID", wintypes.DWORD),
            ("tpBasePri", wintypes.LONG),
            ("tpDeltaPri", wintypes.LONG),
            ("dwFlags", wintypes.DWORD),
        ]

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateToolhelp32Snapshot.argtypes = (wintypes.DWORD, wintypes.DWORD)
    kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    kernel32.Thread32First.argtypes = (
        wintypes.HANDLE,
        ctypes.POINTER(_ThreadEntry32),
    )
    kernel32.Thread32First.restype = wintypes.BOOL
    kernel32.Thread32Next.argtypes = (
        wintypes.HANDLE,
        ctypes.POINTER(_ThreadEntry32),
    )
    kernel32.Thread32Next.restype = wintypes.BOOL
    kernel32.OpenThread.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
    kernel32.OpenThread.restype = wintypes.HANDLE
    kernel32.ResumeThread.argtypes = (wintypes.HANDLE,)
    kernel32.ResumeThread.restype = wintypes.DWORD
    kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel32.CloseHandle.restype = wintypes.BOOL

    snapshot = kernel32.CreateToolhelp32Snapshot(0x00000004, 0)
    if snapshot == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    thread = _ThreadEntry32()
    thread.dwSize = ctypes.sizeof(thread)
    thread_id = None
    try:
        present = kernel32.Thread32First(snapshot, ctypes.byref(thread))
        while present:
            if thread.th32OwnerProcessID == process_id:
                thread_id = thread.th32ThreadID
                break
            present = kernel32.Thread32Next(snapshot, ctypes.byref(thread))
    finally:
        kernel32.CloseHandle(snapshot)
    if thread_id is None:
        raise RuntimeError("could not find suspended emitted-runtime thread")

    thread_handle = kernel32.OpenThread(0x0002, False, thread_id)
    if not thread_handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        if kernel32.ResumeThread(thread_handle) == 0xFFFFFFFF:
            raise ctypes.WinError(ctypes.get_last_error())
    finally:
        kernel32.CloseHandle(thread_handle)


def _terminate_windows_job(job: int) -> None:
    from ctypes import wintypes

    class _BasicAccountingInformation(ctypes.Structure):
        _fields_ = [
            ("TotalUserTime", ctypes.c_longlong),
            ("TotalKernelTime", ctypes.c_longlong),
            ("ThisPeriodTotalUserTime", ctypes.c_longlong),
            ("ThisPeriodTotalKernelTime", ctypes.c_longlong),
            ("TotalPageFaultCount", wintypes.DWORD),
            ("TotalProcesses", wintypes.DWORD),
            ("ActiveProcesses", wintypes.DWORD),
            ("TotalTerminatedProcesses", wintypes.DWORD),
        ]

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.TerminateJobObject.argtypes = (wintypes.HANDLE, wintypes.UINT)
    kernel32.TerminateJobObject.restype = wintypes.BOOL
    kernel32.QueryInformationJobObject.argtypes = (
        wintypes.HANDLE,
        ctypes.c_int,
        wintypes.LPVOID,
        wintypes.DWORD,
        wintypes.LPVOID,
    )
    kernel32.QueryInformationJobObject.restype = wintypes.BOOL
    kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)
    kernel32.CloseHandle.restype = wintypes.BOOL
    handle = wintypes.HANDLE(job)
    try:
        if not kernel32.TerminateJobObject(handle, 1):
            raise ctypes.WinError(ctypes.get_last_error())
        deadline = time.monotonic() + 5
        while True:
            accounting = _BasicAccountingInformation()
            if not kernel32.QueryInformationJobObject(
                handle,
                1,
                ctypes.byref(accounting),
                ctypes.sizeof(accounting),
                None,
            ):
                raise ctypes.WinError(ctypes.get_last_error())
            if accounting.ActiveProcesses == 0:
                break
            if time.monotonic() >= deadline:
                raise RuntimeError("Windows emitted-runtime job did not terminate")
            time.sleep(0.01)
    finally:
        kernel32.CloseHandle(handle)


def _terminate_process_tree(
    process: subprocess.Popen, windows_job: int | None = None
) -> None:
    """Terminate an isolated emitted-runtime process and its descendants."""
    if os.name == "nt":
        if windows_job is not None:
            _terminate_windows_job(windows_job)
    else:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    if process.poll() is None:
        process.kill()


def _run_bounded_process(
    command: list[str],
    *,
    cwd: Path,
    env: dict[str, str],
    input_text: str,
    timeout: int,
    output_limit: int = _LUA_OUTPUT_LIMIT,
) -> subprocess.CompletedProcess:
    """Run an isolated child while draining but retaining only bounded output."""

    def drain(stream, target: list[bytes]) -> None:
        retained = bytearray()
        try:
            while chunk := stream.read(8192):
                remaining = output_limit - len(retained)
                if remaining > 0:
                    retained.extend(chunk[:remaining])
        finally:
            stream.close()
            target.append(bytes(retained))

    options: dict[str, object] = {}
    if os.name == "nt":
        options["creationflags"] = (
            subprocess.CREATE_NEW_PROCESS_GROUP | _WINDOWS_CREATE_SUSPENDED
        )
    else:
        options["start_new_session"] = True

    stdout: list[bytes] = []
    stderr: list[bytes] = []
    with tempfile.TemporaryFile() as input_stream:
        input_stream.write(input_text.encode("utf-8"))
        input_stream.seek(0)
        process = subprocess.Popen(
            command,
            cwd=cwd,
            env=env,
            stdin=input_stream,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            **options,
        )
        try:
            windows_job = (
                _create_windows_kill_on_close_job(process) if os.name == "nt" else None
            )
        except Exception as setup_error:
            try:
                _terminate_process_tree(process)
                process.wait(timeout=10)
            except (OSError, subprocess.SubprocessError):
                raise RuntimeError(
                    "could not terminate suspended emitted-runtime process"
                ) from setup_error
            finally:
                if process.stdout is not None:
                    process.stdout.close()
                if process.stderr is not None:
                    process.stderr.close()
            raise
        if os.name == "nt":
            try:
                _resume_windows_process(process.pid)
            except Exception:
                _terminate_process_tree(process, windows_job)
                raise
        assert process.stdout is not None
        assert process.stderr is not None
        readers = (
            threading.Thread(target=drain, args=(process.stdout, stdout), daemon=True),
            threading.Thread(target=drain, args=(process.stderr, stderr), daemon=True),
        )
        for reader in readers:
            reader.start()
        try:
            returncode = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired as error:
            terminating_job = windows_job
            windows_job = None
            _terminate_process_tree(process, terminating_job)
            process.wait(timeout=10)
            raise RuntimeError(
                f"emitted-runtime self-check exceeded {timeout} seconds"
            ) from error
        else:
            terminating_job = windows_job
            windows_job = None
            _terminate_process_tree(process, terminating_job)
        finally:
            if windows_job is not None:
                terminating_job = windows_job
                windows_job = None
                _terminate_process_tree(process, terminating_job)
            for reader in readers:
                reader.join(timeout=10)
        if any(reader.is_alive() for reader in readers):
            _terminate_process_tree(process)
            raise RuntimeError("emitted-runtime output readers did not terminate")

    return subprocess.CompletedProcess(
        command,
        returncode,
        stdout[0].decode("utf-8", errors="replace"),
        stderr[0].decode("utf-8", errors="replace"),
    )


def _lua_self_check_environment() -> dict[str, str]:
    """Retain only Windows loader state; Lua receives no user initialization."""
    return {
        name: value
        for name in ("SystemRoot", "WINDIR")
        if (value := os.environ.get(name)) is not None
    }


def _perl_self_check_environment() -> dict[str, str]:
    """Retain only Windows loader state; Perl receives no module/user paths."""
    return {
        name: value
        for name in ("SystemRoot", "WINDIR")
        if (value := os.environ.get(name)) is not None
    }


def _haskell_self_check_environment() -> dict[str, str]:
    """Retain only loader state; GHC receives no user package or project state."""
    return {
        name: value
        for name in ("SystemRoot", "WINDIR")
        if (value := os.environ.get(name)) is not None
    }


def _dart_self_check_environment() -> dict[str, str]:
    """Retain only loader state; Dart receives no user package or cache state."""
    return {
        name: value
        for name in ("SystemRoot", "WINDIR")
        if (value := os.environ.get(name)) is not None
    }


def _is_reviewed_dart_version(output: str) -> bool:
    lines = output.strip().splitlines()
    return (
        len(lines) == 1
        and lines[0].startswith(
            'Dart SDK version: 3.12.2 (stable) (Tue Jun 9 01:11:39 2026 -0700) on "'
        )
        and lines[0].endswith('"')
    )


def _self_check_dart(
    dart_output: str,
    sources: dict[str, str],
    python_module,
    dart_executable: Path,
) -> None:
    executable = dart_executable.resolve(strict=True)
    environment = _dart_self_check_environment()
    version = _run_bounded_process(
        [str(executable), "--version"],
        cwd=executable.parent,
        env=environment,
        input_text="",
        timeout=10,
    )
    version_text = (version.stdout + version.stderr).strip()
    if version.returncode != 0 or not _is_reviewed_dart_version(version_text):
        raise RuntimeError(
            "Dart Unicode self-check requires the exact reviewed Dart 3.12.2 "
            f"runtime; received {version_text or 'no diagnostic'}"
        )
    with tempfile.TemporaryDirectory(prefix="unicode17-dart-check-") as temporary:
        temporary_path = Path(temporary)
        (temporary_path / "tracked_artifact_unicode17.dart").write_text(
            dart_output, encoding="utf-8", newline="\n"
        )
        runner = temporary_path / "self_check.dart"
        runner.write_text(_DART_SELF_CHECK, encoding="utf-8", newline="\n")
        result = _run_bounded_process(
            [str(executable), "--disable-dart-dev", str(runner)],
            cwd=temporary_path,
            env=environment,
            input_text=_lua_self_check_payload(python_module, sources),
            timeout=180,
        )
    normalized_stdout = result.stdout.replace("\r\n", "\n")
    if result.returncode != 0 or normalized_stdout != "ok\n":
        detail = result.stderr.strip() or result.stdout.strip() or "no diagnostic"
        raise RuntimeError(f"generated Dart Unicode self-check failed: {detail}")


def _swift_windows_runtime_directory(swiftc: Path) -> Path:
    """Resolve the DLL directory paired with the pinned Windows toolchain."""
    try:
        swift_root = swiftc.parents[4]
    except IndexError as error:
        raise RuntimeError(
            "Swift compiler path does not identify its runtime"
        ) from error
    runtime = (swift_root / "Runtimes" / "6.3.3" / "usr" / "bin").resolve(strict=True)
    if not runtime.is_dir():
        raise RuntimeError(f"Swift runtime path is not a directory: {runtime}")
    return runtime


def _swift_windows_sdk_directory(swiftc: Path) -> Path:
    """Resolve the SDK directory paired with the pinned Windows toolchain."""
    try:
        swift_root = swiftc.parents[4]
    except IndexError as error:
        raise RuntimeError("Swift compiler path does not identify its SDK") from error
    sdk = (
        swift_root
        / "Platforms"
        / "6.3.3"
        / "Windows.platform"
        / "Developer"
        / "SDKs"
        / "Windows.sdk"
    ).resolve(strict=True)
    if not sdk.is_dir():
        raise RuntimeError(f"Swift SDK path is not a directory: {sdk}")
    return sdk


def _swift_windows_linker_arguments() -> list[str]:
    """Resolve only the registered Windows host linker library directories."""
    program_files = Path(
        os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")
    ).resolve(strict=True)
    visual_studio_root = program_files / "Microsoft Visual Studio" / "2022"
    msvc_roots = [
        edition / "VC" / "Tools" / "MSVC"
        for edition in visual_studio_root.iterdir()
        if edition.is_dir()
    ]
    msvc_versions = [
        version.resolve(strict=True)
        for root in msvc_roots
        if root.is_dir()
        for version in root.iterdir()
        if version.is_dir()
    ]
    windows_kits_root = program_files / "Windows Kits" / "10" / "Lib"
    windows_kits_versions = [
        version.resolve(strict=True)
        for version in windows_kits_root.iterdir()
        if version.is_dir()
    ]
    if not msvc_versions or not windows_kits_versions:
        raise RuntimeError("Swift Windows linker prerequisites are unavailable")

    def version_key(path: Path) -> tuple[int, ...]:
        try:
            return tuple(int(part) for part in path.name.split("."))
        except ValueError as error:
            raise RuntimeError(
                f"Swift linker prerequisite has a non-version directory: {path}"
            ) from error

    msvc = max(msvc_versions, key=lambda path: (version_key(path), str(path)))
    windows_kits = max(
        windows_kits_versions,
        key=lambda path: (version_key(path), str(path)),
    )
    library_directories = (
        msvc / "lib" / "x64",
        windows_kits / "ucrt" / "x64",
        windows_kits / "um" / "x64",
    )
    resolved_libraries = [path.resolve(strict=True) for path in library_directories]
    if not all(path.is_dir() for path in resolved_libraries):
        raise RuntimeError("Swift Windows linker library path is not a directory")
    return [
        "-use-ld=lld",
        *[argument for path in resolved_libraries for argument in ("-L", str(path))],
    ]


def _swift_driver_entrypoint(executable: Path, label: str) -> Path:
    """Validate the driver target without replacing its invocation basename."""
    candidate = Path(os.path.abspath(executable.expanduser()))
    resolved = candidate.resolve(strict=True)
    if not resolved.is_file():
        raise RuntimeError(f"Swift {label} executable is not a file: {resolved}")
    return candidate


def _swift_self_check_environment(swiftc: Path, temporary_path: Path) -> dict[str, str]:
    """Provide only reviewed tool paths and contained temporary state to Swift."""
    environment = {
        name: value
        for name in ("SystemRoot", "WINDIR")
        if (value := os.environ.get(name)) is not None
    }
    environment["TMP"] = str(temporary_path)
    environment["TEMP"] = str(temporary_path)
    environment["TMPDIR"] = str(temporary_path)
    if os.name == "nt":
        # The generated executable loads Swift runtime DLLs from this exact,
        # reviewed toolchain directory rather than an inherited search path.
        environment["PATH"] = os.pathsep.join(
            (str(swiftc.parent), str(_swift_windows_runtime_directory(swiftc)))
        )
        environment["SDKROOT"] = str(_swift_windows_sdk_directory(swiftc))
    else:
        # swiftc dispatches the platform linker through PATH. Admit only the
        # root-owned system tool directories, never the caller's search path.
        environment["PATH"] = "/usr/bin:/bin"
    return environment


def _self_check_lua(
    root: Path,
    lua_output: str,
    sources: dict[str, str],
    python_module,
    lua_executable: Path,
) -> None:
    del root  # Kept parallel with the other emitted-runtime call signatures.
    lua = lua_executable.expanduser().resolve(strict=True)
    if not lua.is_file():
        raise RuntimeError(f"Lua Unicode self-check executable is not a file: {lua}")
    environment = _lua_self_check_environment()

    with tempfile.TemporaryDirectory(prefix="unicode17-lua-check-") as temporary:
        temporary_path = Path(temporary)
        generated_path = temporary_path / "tracked_artifact_unicode17.lua"
        runner_path = temporary_path / "self_check.lua"
        generated_path.write_text(lua_output, encoding="utf-8", newline="\n")
        runner_path.write_text(_LUA_SELF_CHECK, encoding="utf-8", newline="\n")
        version = _run_bounded_process(
            [str(lua), "-E", "-v"],
            cwd=temporary_path,
            env=environment,
            input_text="",
            timeout=10,
        )
        version_text = version.stdout + version.stderr
        if version.returncode != 0 or not any(
            line.startswith("Lua 5.4.7") for line in version_text.splitlines()[:1]
        ):
            raise RuntimeError("Lua Unicode self-check requires pinned Lua 5.4.7")
        result = _run_bounded_process(
            [str(lua), "-E", str(runner_path)],
            cwd=temporary_path,
            env=environment,
            input_text=_lua_self_check_payload(python_module, sources),
            timeout=180,
        )
    normalized_stdout = result.stdout.replace("\r\n", "\n")
    if result.returncode != 0 or normalized_stdout != "ok\n":
        detail = result.stderr.strip() or result.stdout.strip() or "no diagnostic"
        raise RuntimeError(f"generated Lua Unicode self-check failed: {detail}")


def _self_check_perl(
    root: Path,
    perl_output: str,
    sources: dict[str, str],
    python_module,
    perl_executable: Path,
) -> None:
    del root  # Kept parallel with the other emitted-runtime call signatures.
    perl = perl_executable.expanduser().resolve(strict=True)
    if not perl.is_file():
        raise RuntimeError(f"Perl Unicode self-check executable is not a file: {perl}")
    environment = _perl_self_check_environment()

    with tempfile.TemporaryDirectory(prefix="unicode17-perl-check-") as temporary:
        temporary_path = Path(temporary)
        lib_path = temporary_path / "lib"
        module_path = (
            lib_path / "CodingAdventures" / "BuildTool" / "TrackedArtifactUnicode17.pm"
        )
        runner_path = temporary_path / "self_check.pl"
        module_path.parent.mkdir(parents=True)
        module_path.write_text(perl_output, encoding="utf-8", newline="\n")
        runner_path.write_text(_PERL_SELF_CHECK, encoding="utf-8", newline="\n")
        version = _run_bounded_process(
            [str(perl), "-T", "-v"],
            cwd=temporary_path,
            env=environment,
            input_text="",
            timeout=10,
        )
        version_lines = (version.stdout + version.stderr).splitlines()
        if version.returncode != 0 or not any(
            line.startswith("This is perl 5, version 38, subversion 2 (v5.38.2)")
            for line in version_lines
        ):
            raise RuntimeError("Perl Unicode self-check requires pinned Perl 5.38.2")
        result = _run_bounded_process(
            [str(perl), "-T", "-I", str(lib_path), str(runner_path)],
            cwd=temporary_path,
            env=environment,
            input_text=_lua_self_check_payload(python_module, sources),
            timeout=180,
        )
    normalized_stdout = result.stdout.replace("\r\n", "\n")
    if result.returncode != 0 or normalized_stdout != "ok\n":
        detail = result.stderr.strip() or result.stdout.strip() or "no diagnostic"
        raise RuntimeError(f"generated Perl Unicode self-check failed: {detail}")


def _self_check_haskell(
    root: Path,
    haskell_output: str,
    sources: dict[str, str],
    python_module,
    runghc_executable: Path,
    ghc_executable: Path,
) -> None:
    del root  # Kept parallel with the other emitted-runtime call signatures.
    runghc = runghc_executable.expanduser().resolve(strict=True)
    if not runghc.is_file():
        raise RuntimeError(
            f"Haskell Unicode self-check executable is not a file: {runghc}"
        )
    ghc = ghc_executable.expanduser().resolve(strict=True)
    if not ghc.is_file():
        raise RuntimeError(f"Haskell Unicode GHC executable is not a file: {ghc}")
    environment = _haskell_self_check_environment()

    with tempfile.TemporaryDirectory(prefix="unicode17-haskell-check-") as temporary:
        temporary_path = Path(temporary)
        module_path = temporary_path / "TrackedArtifactUnicode17.hs"
        runner_path = temporary_path / "SelfCheck.hs"
        ghc_temporary_path = temporary_path / "ghc-tmp"
        ghc_temporary_path.mkdir()
        module_path.write_text(haskell_output, encoding="utf-8", newline="\n")
        runner_path.write_text(_HASKELL_SELF_CHECK, encoding="utf-8", newline="\n")
        version = _run_bounded_process(
            [str(runghc), "--version"],
            cwd=temporary_path,
            env=environment,
            input_text="",
            timeout=10,
        )
        version_text = (version.stdout + version.stderr).replace("\r\n", "\n")
        if version.returncode != 0 or version_text != "runghc 9.4.8\n":
            raise RuntimeError(
                "Haskell Unicode self-check requires pinned runghc 9.4.8"
            )
        ghc_version = _run_bounded_process(
            [str(ghc), "--numeric-version"],
            cwd=temporary_path,
            env=environment,
            input_text="",
            timeout=10,
        )
        ghc_version_text = (ghc_version.stdout + ghc_version.stderr).replace(
            "\r\n", "\n"
        )
        if ghc_version.returncode != 0 or ghc_version_text != "9.4.8\n":
            raise RuntimeError("Haskell Unicode self-check requires pinned GHC 9.4.8")
        result = _run_bounded_process(
            [
                str(runghc),
                "-f",
                str(ghc),
                "--ghc-arg=-ignore-dot-ghci",
                "--ghc-arg=-no-user-package-db",
                "--ghc-arg=-clear-package-db",
                "--ghc-arg=-global-package-db",
                "--ghc-arg=-package-env=-",
                "--ghc-arg=-hide-all-packages",
                "--ghc-arg=-package=base",
                "--ghc-arg=-package=containers",
                f"--ghc-arg=-tmpdir={ghc_temporary_path}",
                f"--ghc-arg=-i{temporary_path}",
                str(runner_path),
            ],
            cwd=temporary_path,
            env=environment,
            input_text=_lua_self_check_payload(python_module, sources),
            timeout=180,
        )
    normalized_stdout = result.stdout.replace("\r\n", "\n")
    if result.returncode != 0 or normalized_stdout != "ok\n":
        detail = result.stderr.strip() or result.stdout.strip() or "no diagnostic"
        raise RuntimeError(f"generated Haskell Unicode self-check failed: {detail}")


def _self_check_swift(
    root: Path,
    swift_output: str,
    sources: dict[str, str],
    python_module,
    swift_executable: Path,
    swiftc_executable: Path,
) -> None:
    del root  # Kept parallel with the other emitted-runtime call signatures.
    swift = _swift_driver_entrypoint(swift_executable, "runtime")
    swiftc = _swift_driver_entrypoint(swiftc_executable, "compiler")

    with tempfile.TemporaryDirectory(prefix="unicode17-swift-check-") as temporary:
        temporary_path = Path(temporary)
        module_path = temporary_path / "TrackedArtifactUnicode17.swift"
        runner_path = temporary_path / "main.swift"
        module_cache_path = temporary_path / "module-cache"
        executable_path = temporary_path / (
            "self-check.exe" if os.name == "nt" else "self-check"
        )
        module_cache_path.mkdir()
        module_path.write_text(swift_output, encoding="utf-8", newline="\n")
        runner_path.write_text(_SWIFT_SELF_CHECK, encoding="utf-8", newline="\n")
        environment = _swift_self_check_environment(swiftc, temporary_path)

        for label, executable in (("runtime", swift), ("compiler", swiftc)):
            version = _run_bounded_process(
                [str(executable), "--version"],
                cwd=temporary_path,
                env=environment,
                input_text="",
                timeout=10,
            )
            version_lines = (
                (version.stdout + version.stderr).replace("\r\n", "\n").splitlines()
            )
            if (
                version.returncode != 0
                or not version_lines
                or version_lines[0] != "Swift version 6.3.3 (swift-6.3.3-RELEASE)"
            ):
                raise RuntimeError(
                    f"Swift Unicode self-check requires pinned Swift 6.3.3 {label}"
                )

        compile_command = [
            str(swiftc),
            "-no-color-diagnostics",
            "-module-name",
            "Unicode17SelfCheck",
            "-module-cache-path",
            str(module_cache_path),
            str(module_path),
            str(runner_path),
            "-o",
            str(executable_path),
        ]
        if os.name == "nt":
            compile_command[1:1] = [
                "-sdk",
                environment["SDKROOT"],
                *_swift_windows_linker_arguments(),
            ]
        compiled = _run_bounded_process(
            compile_command,
            cwd=temporary_path,
            env=environment,
            input_text="",
            timeout=180,
        )
        if compiled.returncode != 0:
            detail = (
                compiled.stderr.strip() or compiled.stdout.strip() or "no diagnostic"
            )
            raise RuntimeError(f"generated Swift Unicode compilation failed: {detail}")

        result = _run_bounded_process(
            [str(executable_path)],
            cwd=temporary_path,
            env=environment,
            input_text=_lua_self_check_payload(python_module, sources),
            timeout=180,
        )
    normalized_stdout = result.stdout.replace("\r\n", "\n")
    if result.returncode != 0 or normalized_stdout != "ok\n":
        detail = result.stderr.strip() or result.stdout.strip() or "no diagnostic"
        raise RuntimeError(f"generated Swift Unicode self-check failed: {detail}")


def _write_or_check(root: Path, target: Path, content: str, check: bool) -> None:
    absolute = root / target
    content = content.replace("\r\n", "\n")
    if check:
        if not absolute.exists() or absolute.read_text(encoding="utf-8") != content:
            raise RuntimeError(f"generated file is stale: {target.as_posix()}")
        return
    absolute.parent.mkdir(parents=True, exist_ok=True)
    absolute.write_text(content, encoding="utf-8", newline="\n")


def _write_bytes_or_check(
    root: Path, target: Path, content: bytes, check: bool
) -> None:
    absolute = root / target
    if check:
        if not absolute.exists() or absolute.read_bytes() != content:
            raise RuntimeError(f"generated file is stale: {target.as_posix()}")
        return
    absolute.parent.mkdir(parents=True, exist_ok=True)
    absolute.write_bytes(content)


def _selected_runtime_self_checks(requested: list[str] | None) -> tuple[str, ...]:
    """Return the emitted runtimes whose official-vector checks must run."""
    if requested is None:
        return (
            "typescript",
            "ruby",
            "elixir",
            "lua",
            "perl",
            "haskell",
            "swift",
            "dart",
        )
    return tuple(dict.fromkeys(requested))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument(
        "--self-check-runtime",
        action="append",
        choices=(
            "typescript",
            "ruby",
            "elixir",
            "lua",
            "perl",
            "haskell",
            "swift",
            "dart",
        ),
        help=(
            "limit emitted-runtime official-vector checks; repeat to select more "
            "than one runtime (default: every emitted runtime)"
        ),
    )
    parser.add_argument(
        "--lua-executable",
        type=Path,
        help=(
            "exact repository-pinned Lua 5.4.7 executable used when the Lua "
            "emitted-runtime check is selected"
        ),
    )
    parser.add_argument(
        "--perl-executable",
        type=Path,
        help=(
            "exact reviewed Perl 5.38.2 executable used when the Perl "
            "emitted-runtime check is selected"
        ),
    )
    parser.add_argument(
        "--runghc-executable",
        type=Path,
        help=(
            "exact reviewed GHC 9.4.8 runghc executable used when the Haskell "
            "emitted-runtime check is selected"
        ),
    )
    parser.add_argument(
        "--ghc-executable",
        type=Path,
        help=(
            "exact reviewed GHC 9.4.8 compiler paired with the Haskell "
            "emitted-runtime check"
        ),
    )
    parser.add_argument(
        "--swift-executable",
        type=Path,
        help=(
            "exact reviewed Swift 6.3.3 runtime driver used when the Swift "
            "emitted-runtime check is selected"
        ),
    )
    parser.add_argument(
        "--swiftc-executable",
        type=Path,
        help=(
            "exact reviewed Swift 6.3.3 compiler used when the Swift "
            "emitted-runtime check is selected"
        ),
    )
    parser.add_argument(
        "--dart-executable",
        type=Path,
        help=(
            "exact reviewed Dart 3.12.2 executable used when the Dart "
            "emitted-runtime check is selected"
        ),
    )
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    license_payload = (root / LICENSE_PATH).read_bytes()
    if hashlib.sha256(license_payload).hexdigest() != LICENSE_SHA256:
        raise RuntimeError("local Unicode License v3 notice is missing or modified")
    upstream_license = _download_exact(
        LICENSE_URL,
        expected_size=LICENSE_SIZE,
        expected_hash=LICENSE_SHA256,
        label="Unicode License v3 notice",
    )
    sources = _download_sources()
    tables = _parse_sources(sources)
    python_output = _render_python(tables)
    csharp_output = _render_csharp(tables)
    typescript_output = _render_typescript(tables)
    ruby_output = _render_ruby(tables)
    elixir_output = _render_elixir(tables)
    lua_output = _render_lua(tables)
    perl_output = _render_perl(tables)
    haskell_output = _render_haskell(tables)
    swift_output = _render_swift(tables)
    dart_output = _render_dart(tables)
    for target in PYTHON_TARGETS:
        _write_or_check(root, target, python_output, args.check)
    _write_or_check(root, CSHARP_TARGET, csharp_output, args.check)
    _write_or_check(root, TYPESCRIPT_TARGET, typescript_output, args.check)
    _write_or_check(root, RUBY_TARGET, ruby_output, args.check)
    _write_or_check(root, ELIXIR_TARGET, elixir_output, args.check)
    _write_or_check(root, LUA_TARGET, lua_output, args.check)
    _write_or_check(root, PERL_TARGET, perl_output, args.check)
    _write_or_check(root, HASKELL_TARGET, haskell_output, args.check)
    _write_or_check(root, SWIFT_TARGET, swift_output, args.check)
    _write_or_check(root, DART_TARGET, dart_output, args.check)
    for target in LICENSE_TARGETS:
        _write_bytes_or_check(root, target, upstream_license, args.check)
    python_module = _load_generated_module(root / PYTHON_TARGETS[0])
    _self_check(python_module, sources)
    selected_runtimes = _selected_runtime_self_checks(args.self_check_runtime)
    if "typescript" in selected_runtimes:
        _self_check_typescript(root, typescript_output, sources, python_module)
    if "ruby" in selected_runtimes:
        _self_check_ruby(root, ruby_output, sources, python_module)
    if "elixir" in selected_runtimes:
        _self_check_elixir(root, elixir_output, sources, python_module)
    if "lua" in selected_runtimes:
        if args.lua_executable is None:
            parser.error("--lua-executable is required for the Lua self-check")
        _self_check_lua(
            root,
            lua_output,
            sources,
            python_module,
            args.lua_executable,
        )
    if "perl" in selected_runtimes:
        if args.perl_executable is None:
            parser.error("--perl-executable is required for the Perl self-check")
        _self_check_perl(
            root,
            perl_output,
            sources,
            python_module,
            args.perl_executable,
        )
    if "haskell" in selected_runtimes:
        if args.runghc_executable is None:
            parser.error("--runghc-executable is required for the Haskell self-check")
        if args.ghc_executable is None:
            parser.error("--ghc-executable is required for the Haskell self-check")
        _self_check_haskell(
            root,
            haskell_output,
            sources,
            python_module,
            args.runghc_executable,
            args.ghc_executable,
        )
    if "swift" in selected_runtimes:
        if args.swift_executable is None:
            parser.error("--swift-executable is required for the Swift self-check")
        if args.swiftc_executable is None:
            parser.error("--swiftc-executable is required for the Swift self-check")
        _self_check_swift(
            root,
            swift_output,
            sources,
            python_module,
            args.swift_executable,
            args.swiftc_executable,
        )
    if "dart" in selected_runtimes:
        if args.dart_executable is None:
            parser.error("--dart-executable is required for the Dart self-check")
        _self_check_dart(
            dart_output,
            sources,
            python_module,
            args.dart_executable,
        )
    print(
        f"Unicode {UNICODE_VERSION} generated and verified: "
        f"{len(tables[0])} combining, {len(tables[1])} decomposition, "
        f"{len(tables[2])} composition, {len(tables[3])} folding, "
        f"{len(tables[4])} uppercase rows; emitted runtime checks "
        f"{','.join(selected_runtimes)}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
