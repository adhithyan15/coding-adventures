# Standalone built-ins qualification

The extraction preserves the standard modules, runtime facade, pins,
independent oracles and byte-sensitive seeds from warehouse commit
`da07fabe621e4f09f8f0a88012b76b52b298ecef`. The specification was committed
before implementation. The Rust workspace gains only the crate member and its
path-package lock entry; no registry versions or dependency grants change.

## Source and parent

- Runtime `src/lib.rs`: `f1e0e0487d5c38db55d31374c7d02663d7d7c5c2`.
- All ten embedded modules: subtree `4c241a0fc7022c48fc197694dbc3cf53350124e6`.
- Capability manifest: `af5d5b08d86a0a9c3fb130e91d39b739aa68bb2c`.
- Corrected language parent: `cfe832957298f4670884d6ae7f78f71b3e804b6b`,
  merged through PR #23792 as `7c230703e473262e703811c156d20961c24d576f`.

All 114 original package blobs except the two BUILD files matched their source
before qualification prose was added. Both BUILD files now run package
capability analysis first. The built-in source/spec and the child's own patch
remain identical through the merge of the corrected language parent.

## Completed checks

The complete package BUILD passes again at
`60b5a53d1fa2d6af044e874b444007ec3ddcce14`, after the language capability
correction was incorporated. Formatting and all-target Clippy with warnings
denied pass on that exact source. Default bounded campaigns, independent
format validators, composition/separator checks, pin/loader checks and all five
documentation tests pass. Longer ignored campaigns remain ignored.

The local capability scan passes on the one runtime source file (12,677 bytes),
reporting no unsafe code, assembly, foreign linkage or FFI. It reports the
language dependency as not analyzed automatically. A separate scan of that
exact parent passes over its 20 source files; that scan retains its five
VER08a G-1 dependency-analysis warnings. Static source/interface reviews cover
the used boundaries; these local results are not a whole-graph certificate.
The Cargo policy verifies 71 approved names across 1,888 manifests. The only
new oracle exception remains in the language parent's dev-dependencies, with
the owner's previously recorded scope; this component adds no exception.

Two read-only security reviews cover runtime/modules/spec claims and the
independent tests/build/workspace integration. Both passed the extracted unit
at tree `b31e002c5d415d4e56af10bd0bc7f3817c1625f3`; runtime, modules and all owned
implementation/test inputs are unchanged by parent propagation. Final review
binds the finishing tree after the language parent's squash is incorporated.

## Verified parent incorporation

PR #23792 merged at its exact reviewed head. The child first contains that
final head, then incorporates the squash through CI-S19's verified merge-tree
procedure. Its own patch before and after the squash is byte-identical.
No Rust or grammar input differs from the fully qualified corrected-parent
source at `2248d8c459a10526ea8a69430810b7e64007d085`; the only additional
upstream content is unrelated REPO01 specification prose. Complete BUILD and
all-target Clippy evidence therefore applies to the same owned source.
Formatting and the 71-name/1,888-manifest Cargo policy pass again against the
merged main branch after incorporation. The finishing README retains all four
previously tested code blocks unchanged.

## Scope and limitations

Modules are embedded data served through the injected ModuleLoader interface.
The reserved built-in namespace is checked before caller-supplied fallback;
byte limits are checked before copying. No filesystem or network loader is
constructed, and the empty capability declaration is unchanged. BuiltIn
construction stays sealed and pin behavior retains its documented cross-build
limitation. Recognized format subsets and separator limitations are preserved.

Two MIME fuzz seeds deliberately retain trailing spaces. All seed bytes match
the source Git blobs; source/docs whitespace validation excludes only that seed
directory, and Rust formatting is checked separately. The secret scan's only
hits are the reserved invalid-userinfo example URL in tests/url.rs; there are
no real credentials in that fixture.

Linux checks above do not claim Windows execution of this child. The language
parent's Windows CI passed independently. The parent merge and squash
incorporation preconditions are satisfied; the finishing tree still requires
its exact security-review binding and CI-S19 queue gate before release.
