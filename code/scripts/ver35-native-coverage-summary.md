# Native producer coverage summary data

`ver35_native_coverage_summary.decode_native_coverage(payload, source=...)`
admits only the pinned LLVM line-only LCOV summary shape for the fixed native
producer source role. Both inputs are immutable bounded bytes. No file/path,
host service, threshold or profile override is acquired by this receiver.

Exactly one SF/FNF/FNH/BRF/BRH/LF/LH/end record is accepted in pinned order,
with canonical bounded unsigned counts. Found counts must be positive; hits
cannot exceed totals. This closed admission profile also caps LF by the
supplied source's raw physical LF bound. In pinned LLVM, LF/LH sum coverage over
function groups and do not enumerate unique file lines; that cap does not
establish mapping completeness. Detailed file metrics remain separately named
under the separate VER35bu follow-up tracked by #21303, outside this delivery.
Zero-hit data stays valid low-coverage data. Branch counts
must be zero in this line-only profile, and branch/region coverage remain
unmeasured. Reported function/line basis points use downward-rounded integer
arithmetic, with no floating percentages or zero-denominator perfect scores.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_native_coverage_summary.py

The result freezes original summary bytes and raw source identity/counts.
BOM, CRLF and UTF8 bytes are preserved; this does not parse Rust or prove that
the reported counts came from that source. Consistent fabricated data can
decode. Descriptions omit source bytes, retain unauthenticated/data-only and
unbound instrumented/production artifact states, and never grant capability
or release eligibility.

Instrumented builds, exact matching LLVM tool admission, isolated bounded
profile capture/processing and actual measurements follow separately. The
production ELF and instrumented ELF remain distinct artifacts. Dependencies,
compiler/library implementation, semantic honesty and F13 stay unmeasured or
unresolved; this parser does not report a native coverage pass.

See [VER35bl](../specs/VER35bl-native-coverage-summary.md) and #21292.

Standalone delivery #22003 keeps the reviewed production receiver unchanged.
For CI-S16/#21985, direct closed-argument and fresh-description controls replace
historical cold-import/module/host replacement tests. These controls establish
no runtime denial of ambient services and add no policy or parsing allowance.
The broader native measurement and release obligations remain open in #21292.
