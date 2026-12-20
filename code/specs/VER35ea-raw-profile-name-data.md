# VER35ea — Raw profile-name blocks are opaque labels

Work item #22008 under #22005/#22007/#21303/#21161/#21158. This is a local
data-only mapping prerequisite, with existing PR babysitting and publication
order first. Commit this contract before implementation. No native execution.

## Original bytes and pinned public framing

Add `ver35_profile_names.decode_profile_names(payload)`, accepting original
immutable ELF bytes only and re-admitting the unchanged VER35dy envelope
profile. Do not require decoded filename DTOs or accept paths, versions,
backends, inflaters, limits or caller parsers. All earlier bounds remain.

Pinned LLVM0a5579eb649d3634a9c30ac873300cc2944fa070
`llvm/lib/ProfileData/InstrProf.cpp`573–613,709–744 defines consecutive name
blocks. Each has unsigned decoded-size and compressed-size-or-zero prefixes,
then the declared literal or ordinary zlib body. Byte0x01 separates names
inside the decoded body (`InstrProf.h`225). The reader skips zero bytes after
each complete block, including a final suffix; it does not skip leading zero
padding. Preserve every block boundary and actual padding extent rather than
inventing an alignment. The unchanged outer profile-name section limit64KiB
bounds all wire data and padding.

Require canonical unsigned64 prefixes of at most10bytes: no redundant terminal
zero groups, overflow, missing termination or truncation. Require decoded size
1..64KiB per block; body length is compressed size when positive, otherwise
decoded size, with a complete extent inside the original section. At most64
blocks and512KiB aggregate declared decoded bytes. Validate ALL headers, wire
extents, padding runs and both block/decoded-byte aggregate budgets before
creating the first decompressor. Every remaining nonzero boundary starts a
new complete block; do not ignore unknown trailing bytes.

## Bounded decoding and opaque ordered names

Literal bytes retain their declared exact extent. Zlib uses an established
standard library with output ceiling declared size+1, exact output length,
end-of-stream and no unused or unconsumed input. No unbounded flush, supplied
dictionary, concatenated stream, trailing data, alternate codec, retry or
caller decoder. A compressed block's wire extent does not consume the next
block or its padding.

After each bounded decode, count separator bytes before allocating names.
Require1..1024 names per block and at most4096 aggregate names. Finish these
population checks for ALL decoded blocks before slicing the first name.
Require each name1..4096 bytes before slicing; empty leading/interior/trailing
names refuse, matching the public `addSymbolName` empty-name guard
(`InstrProf.h`647–665). Preserve duplicate names in original order; do not
apply the native symbol table's deduplication. Names are opaque bytes: retain
invalid UTF8, embedded NUL and path-like strings inside their explicit body
extents. Embedded NUL is name data, while zeros after a body are framing
padding. No decoding, demangling, normalization, path lookup or host authority.

Return frozen envelopes plus immutable ordered blocks retaining section
offsets, original header/body/padding, complete encoded block identity,
declared sizes/compression mode, derived decoded buffer and byte names.
Fresh descriptions give original/derived scopes, bounded indices/counts and
length/digest identities without plaintext labels. Fixed errors disclose no
name, path, compressed input, digest or caller value.

## Controls and delivery limits

Independent byte fixtures cover literal/zlib modes, multiple blocks, absent/
arbitrary zero padding, and an embedded zero distinguished from padding.
Exercise real block, name-population, per-name, decoded-byte and aggregate
caps and+1; a combined-max positive must fit the unchanged64KiB wire cap.
The literal maximum is constrained by header bytes inside that outer cap;
use a compressed positive for the full64KiB decoded-block maximum. Test
canonical/truncated/overflow prefixes, incomplete wire extents, extra trailing
bytes, false decoded sizes, corrupt/incomplete/dictionary/concatenated/trailing/
over-output zlib streams, empty/duplicate/binary names, immutable private
descriptions and closed APIs. Later-invalid premises must distinguish aggregate
planning from earlier inflation/name parsing. No imported-state or limit
patching (CI-S16).

Run focused meaningful coverage, the full related stack, registry contract
tests and the new registered check, Ruff, docs/lessons and independent
exact-head review before finalizing a verified local bundle. Keep retained
actual-artifact inspection private and data-only.
Refresh main/dependencies/checks/review before publishing a main-based PR.
Return the borrowed warehouse checkout after shelving; never remove that
physical checkout on a borrowed-shelf PR's merge.

This is profile-name data, not a function/symbol universe or authenticated
identity. A reported name count does not equal a semantic function count or
the raw function-envelope population; do not infer correspondence from counts.
Opaque NameRef/FilenamesRef resolution, filename decoding, semantic
function identity/deduplication, counters/regions, exact source spans, complete
mapping/function/instruction universes, source/native/SDK/tool/evidence binding,
complete effects, authenticated origin, capability verdict and eligibility
remain unestablished or unevaluated. No executor/store/provider adoption,
registry/key/account/enrollment/F13 or package qualification operation.

## Fresh-main delivery contract

Deliver #22008 on actual main a10f44dc1a75336bc4d650081ef45a12207cf355
after actual raw filename #22067/envelope #22066 merges. Keep the complete
original normative prefix above and all six original non-spec blobs/modes
exact. Preflight the whole recursive local production/test import closure,
requiring every prerequisite to equal the approved shelf and actual main.
Commit this specification before tests; then preserve tests/registry first
and observe their missing-module refusal before implementation.

Run focused real coverage, all related pure data modules, registry contracts
and only the new registered command, scoped source policy, Ruff/docs/lessons/
whitespace and preservation proofs. Independent exact-head review precedes
normal push/protected squash auto-merge; max2own main PRs. Verify actual merge
twice at expected head and both named native gates before normal final/original
archive pushes, explicit fetch/reachability and clean owned checkout removal.
Do not remove the separate borrowed warehouse checkout.

No actual private artifact/native/candidate/SDK/registry/key/account/signing/
F13 operation. This bounded opaque data neither certifies effect honesty nor
establishes a function universe, authenticated source/origin or eligibility.

## Delivery observations

The complete recursive local production/test import closure has six exact
original/main prerequisite blobs. Tests/registry committed first and the
missing-module refusal was observed before preserving the implementation.
All six original non-spec blobs/modes and the entire normative prefix remain
exact; only standalone delivery/observation appendices extend the specification.

Fresh checks pass: twelve focused groups cover all110statements and38branches;
267related pure tests across28modules have zero skips (candidate/artifact-entry/
release-floor execution excluded).17registry contracts pass;40entries validate
structurally and ONLY the new profile-name command was executed. Two scoped
Python files have zero policy findings and pass Ruff. Docs/3007lessons and
whitespace pass. These are development data checks, not semantic function
resolution, complete universe/effects/origin/SDK/CI or eligibility evidence.
No actual private artifact inspection or native/registry/signing action ran.
