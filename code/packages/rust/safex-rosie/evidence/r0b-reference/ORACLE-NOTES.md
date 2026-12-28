# Rosie R0b reference preparation: static scope

Pinned upstream Rosie v1.4.1 is commit `24dd25e12e650595bb9d37e2d4d12eb45408487a`.
The tag object's target is a different Git object; use the commit ID. The local
complete source is under `../rosie-official-v1.4.1/source-complete` with all five
exact gitlink archives recorded by the acquisition manifest. No verified release
executable was available at the initial inventory. This preparation did not
build or execute upstream source. An eventual result must be described as a
source-built upstream reference with the recorded CLI-disabled recipe, not as an
official distributed binary or a reproducible reconstruction of a release build.
Commit/archive/produced-file hashes establish identities; no signature or
executable-authenticity proof is supplied.

`build.sh` has been statically reviewed against the explicit Make target closure.
It builds vendor Lua's archive and luac, compiles the upstream Lua assets, copies
private RPL/assets, and requests only `binaries/librosie.so`. Empty `ROSIE_CLI=`
and `LUADEBUG=` disable CLI/repl/readline. Zero would not disable an ifdef.
The selected recipes contain no fetch/network/install/system-prefix writes.
They do run trusted toolchain commands and newly built luac as part of building;
this is not a filesystem/network sandbox or a full upstream/dependency audit.
Avoid root default, fetch, compile, all, check, test and install targets. The
root README's libbsd preflight is not needed by these selected complete source
files; readline headers are needed only by excluded interactive components.
The script has not been executed by this reviewer. Parent-owned resource caps,
command logs and post-build hashes remain required.

The complete source agrees with the independently retrieved pinned Makefiles
and source records in `manifest.json`. `target-closure.json` records selected
Makefile, script, native API and encoder hashes. The custom vendor Lua reports
5.3.2 in its header. `src/lua/init.lua:364` selects RPL 1.3; the older prose
reference's RPL 1.2 title is not an executable version observation.

## Native API and host projection

Call `rosie_home_init` once with the explicit private runtime directory before
any other API, then `rosie_new`. The pinned successful initialization path leaves
an initially NULL/zero messages object unchanged, so the proposed strict check
is consistent. Compile unchanged source with `rosie_compile`; API success and a
positive pattern handle are separate requirements. Preserve compilation messages.

`rosie_match2` is a prefix query at an explicit byte offset. Use encoder `json`,
startpos = zero-based offset + 1, endpos = 0, collect_times = 0. The VM subtracts
one from positive positions; default endpos=0 becomes input.len. A nonzero endpos
is a subject boundary, not an instruction to require consumption of that subject.
Input is length-delimited and can include NUL/newlines. Do not use strlen for input.

API status 0 is insufficient by itself. With status success, a NULL data pointer
and length 0 is NO_MATCH; NULL and length 1 is MATCH_WITHOUT_DATA; other sentinels
are errors. Require abend=0 and classify API/output failures separately. Copy
result bytes before the next call because the library reuses its output buffer.
Native JSON s/e are 1-based half-open byte offsets: subtract 1, check bounds,
UTF-8 boundaries for the offered text domain, and exact data bytes. The proposed
C driver writes these length-delimited result bytes before freeing its input or
making another call; no lifetime/framing blocker was found statically.

Only the accepted R0a-derived nonempty printable-ASCII literal/raw-group profile
is covered by this preparation. Literal compilation decodes into P(str); raw
sequence composes those PEGs in order. There is no CR normalization stage here.
Top-level/cooked sequences, parentheses, names and other PEG features stay refused.

AtStart is the native prefix query at byte offset zero. WholeText can be an
explicitly labeled host projection that accepts a successful prefix only when
its end equals input length: this is valid for the fixed nonempty literal
sequence profile, not a general PEG WholeText implementation. Search can be a
bounded host adapter that submits prefix queries at successive admitted UTF-8
boundaries and selects the first successful native query. Stop on any refusal.
Do not call this native CLI search-span behavior: prelude `find:` root matches
include skipped prefix, while the selected match is a subcapture. Likewise,
`--wholefile` changes input framing, not match anchoring.

For source `"ab"` or `{"a" {"b"}}`, the following is the source-derived adapter
model to verify later, not executed official observations. Spans are zero-based:

| Input notation | AtStart | WholeText | Search adapter |
|---|---|---|---|
| empty | none | none | none |
| `a` | none | none | none |
| `ab` | 0..2 | 0..2 | 0..2 |
| `abX` | 0..2 | none | 0..2 |
| `Xab` | none | none | 1..3 |
| `a b` | none | none | none |
| `ab\n` | 0..2 | none | 0..2 |
| `\0ab` | none | none | 1..3 |
| `ab\0` | 0..2 | none | 0..2 |
| `🙂ab` | none | none | 4..6 |

Pinned json.c has a NUL escaping caveat: its fast escape condition excludes c==0,
although the table contains a NUL escape. A matched NUL could therefore make its
JSON invalid. No such execution was attempted. This literal profile's matched
bytes are printable ASCII; input NUL outside that match is still significant.
The outer helper must reject malformed JSON rather than repair it or infer a
match. Broader byte-pattern/encoder conformance is separate future work.
