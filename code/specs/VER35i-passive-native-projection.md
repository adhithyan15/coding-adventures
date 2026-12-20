# VER35i — Passive native runtime projection

**Work item:** [#21198](https://github.com/adhithyan15/coding-adventures/issues/21198).
**Parent:** VER35g, #21189.

## Narrow profile

Inspect immutable bytes only: no path lookup, subprocess, loader invocation or
DSO loading. The initial profile admits ELF64 little-endian dynamically linked
Linux executables (ET_EXEC/ET_DYN), expected x86_64 or aarch64, ABI SYSV/Linux,
with the reviewed glibc interpreter for that architecture. Static executables,
other ABIs/loaders and unknown program-header/dynamic directives are unsupported,
not grounds for a host execution fallback. Section tables are not the loader's
authority and are not used to find its dependency strings.

Return the exact input SHA-256/length, profile version, expected architecture,
interpreter and ordered unique DT_NEEDED sonames. This establishes a bounded
loader-requirement projection only. It does not resolve names, authenticate
runtime libraries, validate machine instructions/relocations, prove source
behavior or qualify a release. All candidate code, including initialization
and finalization, still needs outer isolation and complete observation. F13
remains unavailable.

## Bounds and interpretation

Require exact header/program entry sizes, one to 128 program headers and a
64 MiB file limit. Check every segment's file bounds, address arithmetic,
file/memory sizes and alignment. Bound mapped sizes to 512 MiB, alignment to
2 MiB; reject overlapping LOAD virtual ranges or rounded mapping pages,
writable-executable LOADs, and require exactly one explicit non-executable
GNU_STACK header rather than assuming a missing header's host default.
The entry point must be in executable file-backed LOAD data.
Admit only standard LOAD/DYNAMIC/INTERP/NOTE/PHDR/TLS, NULL and reviewed GNU
EH_FRAME/STACK/RELRO/PROPERTY headers.

Use 4 KiB mapping granules for x86_64 and conservatively 64 KiB for aarch64;
require matching file/virtual granule offsets. The ELF header and complete
program table must be in one readable offset-zero LOAD. If present, PT_PHDR
must describe that same table and mapping, so the loader cannot see a different
program table from the one inspected. Require exactly one LOAD whose file range
contains the program-table start, and require that it contains the complete
table and is the admitted first offset-zero header LOAD. A second file alias
must be refused even when its virtual pages do not overlap: Linux selects
AT_PHDR from the last LOAD containing that offset. Require strictly ascending
LOAD virtual addresses. Unknown granule/layouts are unsupported.

Require exactly one interpreter and dynamic segment. Interpreter bytes must
have one terminal NUL, no embedded/trailing string and match the architecture's
code-owned loader path. Dynamic bytes must agree with the actual file-backed
LOAD virtual mapping, not merely PT_DYNAMIC's proposed file offset. Require
one unambiguous mapping for every metadata range inspected.

Bound the dynamic table to 512 entries, require DT_NULL and all-zero trailing
padding. Other than DT_NEEDED, duplicate tags are refused. Admit only the
reviewed ordinary relocation/symbol/hash/version/init/fini metadata tags; reject
RPATH/RUNPATH, text relocations, FILTER/AUXILIARY/AUDIT and unknown directives.
DT_FLAGS permits only BIND_NOW/STATIC_TLS; DT_FLAGS_1 permits only NOW/PIE.
DT_DEBUG must be zero. These restrictions do not certify initialization or
relocation code as safe.

Resolve DT_STRTAB/DT_STRSZ through LOAD mapping, with at most 64 KiB. Require
terminal NULs, at most 32 needed names, each a nonempty ASCII soname of at most
128 bytes using letters/digits/underscore/plus/hyphen/dot and beginning with a
letter/digit/underscore. No slashes, backslashes, expansion variables, control
characters, empty/duplicate names or out-of-range/unterminated offsets.

## Acceptance and follow-up

Use harmless byte fixtures for header/mapping/overflow/type/flag/directive/
interpreter/name/budget mutation controls and section-table independence.
Cross-check known trusted compiler output as data, never execute unknown code
to discover dependencies. Preserve unsupported cases explicitly.

The next runtime provider must bind these names and the loader to exact
authenticated approved bytes, recursively qualify their runtime closure and
stage immutable inputs under the first-instruction observer. A clean projection
alone cannot mint such a binding or permit F13 to pass.

## Standalone main delivery

For #21993, deliver the reviewed pure byte projection before raw coverage
section inventory #21405. Merged #21344 is a different loader-request journal
contract. Preflight the entire production/test import graph before copying
code: the production module has standard-library dependencies only, and its
self-contained test fixture imports only this module and standard libraries.
Preserve production bytes and the trusted expected architecture API. Align
old tests with CI-S16/#21985 using direct closed-argument/frozen-record
controls and real 64MiB file / 512-entry dynamic-table boundaries and +1
rather than changing code-owned limits or host functions. No parser/backend
knob or policy allowance is added. Unit tests do not demonstrate runtime
denial of ambient services. This remains passive metadata correspondence;
all dependency authentication, instruction/relocation/startup observation,
source/effect/origin/capability/eligibility obligations remain separate.
The reviewed local shelf was prepared in a borrowed active warehouse checkout,
which must be returned afterward and preserved on any delivery merge. A separate
dedicated main-delivery checkout belongs to its PR: preserve its final published
head remotely, then clean that owned checkout after verified merge under
AGENTS.md. This cleanup rule never transfers ownership of the borrowed warehouse.
No native execution, registry, key/account/enrollment/F13 or qualification operation.
