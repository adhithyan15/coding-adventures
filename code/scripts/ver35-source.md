# Pilot source objects

`ver35_source.admit_codec_source(revision, read_object)` traverses the expected
Git commit and fixed pilot paths, verifies each object identity/type/budget,
and returns the thirteen selected source byte payloads. Selected paths must
have regular non-executable files through directory entries; linked, submodule,
missing, malformed or oversized inputs are refused with `SourceError`.

`GitObjects` supplies a bounded POSIX adapter over a trusted immutable Git
directory. Its executable is an explicit absolute trusted path (default
`/usr/bin/git`), and it invokes only `cat-file --batch`, with replacement refs,
lazy fetching, hooks, pager, inherited configuration and network protocols
disabled. Unsupported Git versions fail. Header/payload framing, byte limits,
session deadlines and child cleanup are checked. Candidate configuration and
source modules are never executed. Git directory metadata/configuration and
the host executable must belong to the trusted application.

The expected revision must come from independently authorized release context;
this helper does not select or authorize it. It retains Git SHA-1's identity
assumption and does not replace artifact SHA-256 or hardware signing. Keep the
returned mapping immutable and pass it to the separate VER35e export checker
with the archive reader's independently retained compressed identity. Neither
helper authenticates report claims, proves capability honesty or grants F13.
Complete source admission refuses a missing ASSURANCE.md; a rendered file's
presence does not authenticate its claims.

See [VER35f](../specs/VER35f-source-object-admission.md) for budgets and remaining
workflow boundaries. Trusted-main workflow integration must load this helper
and all imports from the trusted tool closure, never candidate checkout code.

`admit_core_alloc_source` separately fixes VER35ap's fourteen selected files,
including src/capabilities.rs, with identical object/type/path/byte limits.
The legacy reader still selects its original thirteen paths, including when
other unselected files exist in the same tree. Pair each reader with its
matching closed export checker; never infer the profile from candidate data.

Run the harmless source/object/protocol controls from the repository root:

```sh
python3 -m unittest discover -s code/scripts/tests -p test_ver35_source.py
```
