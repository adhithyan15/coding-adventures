# B06b — Leaving Vitest, and the Host-Port Rule That Makes It Stick

## Overview

B06 Phase 1 moves every TypeScript package from `vitest` to Node's built-in
test runner plus our own `@coding-adventures/test-bootstrap` (TF01a). Waves
10 to 36 moved about 360 packages. This spec covers the remainder, and it
does two things B06 did not:

1. It adds a **per-manifest ratchet**, so that finishing the migration is a
   matter of deleting files from a list, and so the list can never grow.
2. It states the **host-port rule** that the remaining packages must follow
   when they migrate. They must not trade `vitest` for some other way of
   reaching the filesystem, the clock or the browser DOM directly. They
   get those through the TypeScript capability lane (generated from
   `required_capabilities.json`, tested against the simulated host; see
   `code/specs/D21a-typescript-capability-lane.md`), with recorded interim
   bridges until that lane exists.

B06b is about the Vitest exit, the ratchet, the inventory and the wave
order. It does not design the capability lane or any DOM interface.

**Revised 2026-12-25 (owner decision "BR04 DomPort").** The DOM interface is
[BR04](BR04-repo-owned-dom.md)'s `DomPort`. The DOM sections and wave 4 below
now depend on BR04, not on a `ui` slice of D21a.

The second point is the reason this is not just a mechanical job. About half
of the remaining packages cannot be moved by swapping a runner, because their
tests rely on `vi.mock`, on `jsdom`, or on real host access that the new
repo rules (CLAUDE.md rules 16 to 19) no longer allow reusable code to have.

## Status and the remaining inventory

Measured on `origin/main` (2026-12-17, after Wave 36), in a sparse
checkout of `code/packages/typescript`, `code/programs/typescript` and
`code/scripts`. All of these numbers are reproducible; the commands are given
so that a later reader can re-measure instead of trusting this page.

**Manifests declaring legacy test tooling: 128.** This is computed by the
ratchet gate itself (the next section), which reuses the npm inventory of
`third_party_dependency_policy.py`, so local `file:` edges and aliases are
resolved exactly as the allowlist gate resolves them:

```text
python3 code/scripts/vitest_legacy_policy.py inventory
```

| Legacy name | Manifests |
|---|---:|
| `vitest` | 123 |
| `@vitest/coverage-v8` | 111 |
| `jsdom` | 33 |
| `@testing-library/react` | 19 |
| `@testing-library/jest-dom` | 16 |
| `@testing-library/dom` | 1 |
| `happy-dom` | 1 |
| `jest`, `ts-jest`, `@types/jest` | 1 each |

The union is 128 rather than 123 because five manifests declare `jsdom`,
`jest` or a related name without declaring `vitest`.

**What the remaining 123 `vitest` packages need.** The following counts come
from scanning each package's `package.json`, `src/` and `tests/` (excluding
`node_modules`, `dist` and generated output). They are heuristic greps, not
a type-aware analysis, so treat them as a sizing aid, not a proof. Categories
overlap.

| Category | Packages | How measured |
|---|---:|---|
| Plain: no DOM dependency, no `vi.*`, no direct host access in `src/` | 59 | none of the columns below is non-zero |
| Declares `jsdom`, `happy-dom` or `@testing-library/*` | 32 | manifest dependency tables |
| Tests use `vi.*` (`vi.fn`, `vi.spyOn`, fake timers, `vi.mock`) | 27 | `grep -E '\bvi\.'` over `tests/` |
| ... of which `vi.mock` / module mocking | 3 | `grep -E 'vi\.(mock\|doMock)'` |
| `src/` calls host APIs directly (fs, child_process, `process.env`, clock, randomness) | 35 | import and call patterns over `src/` |
| `src/` touches the DOM directly | 43 | `document.`, `window.`, `HTMLElement`, `addEventListener`, ... |
| ... of which programs (apps) rather than libraries | 25 | path under `code/programs/` |
| ... of which import `react` | 21 | `from 'react'` in `src/` |

A wider host-API net (including `node:path`, any `setTimeout` or `Date`) finds
about 65 packages; this spec uses the narrow 35 because `node:path` string
manipulation and timers inside a test helper are not what the port rule
targets. The Wave plan below re-measures per package before touching it.

**Why the allowlist gate was not enough.** The npm allowlist
(`code/specs/data/third-party-dependencies/npm-allowlist.json`) is keyed by
dependency *name*. As long as any package still uses `vitest`, the name must
stay on the list, so a brand-new package may declare `vitest` freely and the
gate stays green. This has happened: six packages created after 2026-11-26
(`os-architecture-simulator`, `unix-history-simulator`,
`riscv-core-adapter`, `rank-statistics`, `microbenchmark` and the products
site) declare it. A name-level ratchet cannot see growth in the *number of
users* of a name. The per-manifest ratchet below can.

**`vite` is not test tooling where it builds apps.** Among the manifests that
declare both `vite` and `vitest`, all but two invoke `vite` as a command
(`"dev": "vite"`, `"build": "vite build"`, `"preview": "vite preview"`); that
is application dev-server and bundler tooling and this spec leaves it alone.
The two exceptions are `script-ductus`, whose `vite` devDependency no script
runs (it is there for `vitest`), and `vite-plugin-lattice`, which is itself a
Vite plugin and legitimately peers on `vite`. Measured by checking every
script string for a `vite` command word that is not `vitest`. The wave PR for
`script-ductus` removes `vite`; `vite-plugin-lattice` keeps it. `vite` and
`@vitejs/plugin-react` stay on the npm allowlist.

## The per-manifest ratchet

A directory of small JSON files, one for each manifest that is still allowed
to declare legacy test tooling:

```text
code/specs/data/vitest-legacy/
  README.md
  code__packages__typescript__cache.json
  code__programs__typescript__visicalc.json
  ...
```

Each file is named from the manifest path (everything before `/package.json`,
with `/` replaced by `__`) and holds exactly:

```json
{
  "manifest": "code/packages/typescript/cache/package.json",
  "legacy_names": ["@vitest/coverage-v8", "vitest"]
}
```

`legacy_names` is sorted and unique. The file is serialized with two-space
indentation and a trailing newline, and the gate compares bytes, so a drift in
content cannot hide behind a semantically equal rewrite.

### Legacy names

`vitest`, any `@vitest/*`, `jsdom`, `happy-dom`, any `@testing-library/*`,
`jest`, `ts-jest` and `@types/jest`. They are matched after the npm alias
and `file:` resolution that the policy script already performs, in all four
dependency tables (`dependencies`, `devDependencies`, `peerDependencies`,
`optionalDependencies`).

### Rules

1. A manifest that declares a legacy name and has no inventory file fails. The
   message names the manifest and the dependency, and says to migrate the
   package to `test-bootstrap` rather than add an inventory file.
2. An inventory file whose manifest no longer declares every name listed, or
   whose manifest no longer exists, is stale and fails. The set only shrinks.
3. File content must match exactly: the right manifest, the exact set of
   legacy names. If a manifest drops `jsdom` but keeps `vitest`, the file has
   to be rewritten, not just left.
4. An inventory file name must equal the name derived from its `manifest`
   field, two files may not name the same manifest, and nothing but `*.json`
   shards and `README.md` may live in the directory.
5. Shards must be tracked by git, regular files, resolving inside the
   repository (no symlinks, no `..`). The manifest path must be a tracked
   `package.json` path. These checks reuse the policy script's discovery
   helpers (`git_npm_manifests`, `build_npm_inventory`,
   `is_regular_repository_path`, `tracked_text_documents`) rather than a new
   walker.

Adding to the directory is the one thing the gate does not forbid by
itself: a developer could add a shard to cover a new `vitest` manifest. That
is what the base-ref check is for. In CI the gate is run with
`--base-ref origin/main` and fails if the set of shards contains a manifest
that the base ref did not have a shard for, or a shard that lists a legacy
name the base shard did not list. Growth is rejected the same way the
allowlist rejects growth. (The base-ref check is skipped only while the base
predates the directory, which is how the seeding PR itself passes.) The
one-off `seed` subcommand writes the initial shards and refuses to run once
any exist.

### Why a sibling script

The ratchet lives in `code/scripts/vitest_legacy_policy.py`, not in
`third_party_dependency_policy.py`, and runs in the same CI step as the
allowlist gate. The policy script is already 2,200 lines of per-ecosystem
parsing, and every migration-wave PR will touch the ratchet's data; keeping
the logic in a small sibling avoids merge pressure on the large file. The
sibling imports the policy script's helpers, so it cannot drift from its
notion of "tracked manifest" or "local edge". It runs in the same CI step list as the
allowlist gate (`.github/workflows/ci.yml`, directly after
`test_third_party_dependency_policy.py`), with its own unit tests.

### How a wave PR updates it

A wave PR that migrates a package deletes the package's `package.json`
legacy names *and* the package's shard in the same commit:

```text
git rm code/specs/data/vitest-legacy/code__packages__typescript__bezier2d.json
```

Because each shard is its own file, concurrent wave PRs delete disjoint
files and do not conflict, which a shared list would not allow. If a package
drops some legacy names but not all, rewrite its shard. The gate's error
message prints this recipe.

When the directory is empty, the final step removes `vitest`,
`@vitest/coverage-v8`, `jsdom`, `happy-dom`, `@testing-library/*`, `jest`,
`ts-jest` and `@types/jest` from the npm allowlist, which the existing
stale-name rule requires anyway, and the gate script itself can be
simplified to "no manifest may declare any legacy name".

## The host-port rule

A package migrated in this program, and any new package, follows rules 16 to
19 of CLAUDE.md, VER00 section 8.6.4 and spec 13:

- **No direct host authority in reusable code.** Library `src/` must not
  import `node:fs`, `node:child_process`, `node:os`, `node:net`, `node:http`
  and friends, read `process.env`, `process.argv` or the standard streams,
  call `Date.now`, `new Date()` or `performance.now` for the current time,
  call `Math.random` or `crypto` for entropy, or reach `document`, `window`,
  `localStorage` or `fetch`.
- **Access comes through the TypeScript capability lane.** The package
  declares what it needs in `required_capabilities.json` (fs, net, proc, env,
  time, rand, ui/DOM and so on). A generator turns that declaration into a
  narrow per-package module whose operations are the D21 capability
  operations, taking sealed, attenuated handles as arguments (VER00
  8.6.4). Tests run against the simulated host of VER00 section 6 (in-memory
  filesystem, virtual clock, seeded randomness, simulated network, simulated
  DOM) and against generated failure suites (fault plans, section 6.2:
  ENOENT, EACCES, ENOSPC, EBUSY, partial writes, clock jumps, connection
  resets), fuzzing and hostile inputs (section 6.4). The simulated host never
  ships. The real backend is linked only at the application boundary (a
  program's `main` or entry file).
- **That lane does not exist for TypeScript yet.** Go and Rust have partial
  lanes (`capability-cage` with its `Backend` interface; Rust is HTTP-only
  today). The DOM does not wait for that lane: `typescript/dom-port` exists
  (BR04 B1). The TypeScript lane is specified separately in
  `code/specs/D21a-typescript-capability-lane.md` (in progress on branch
  `claude/d21a-ts-capability-lane`). B06b does not design it. B06b only
  depends on it, and sequences the host and DOM waves after its first slices.
- **No module mocking as a substitute.** `vi.mock`, `mock.module`,
  `jest.mock`, monkey-patching of `fs` and loader tricks that swap modules
  are never acceptable. A test that has to mock a module has found a missing
  capability. `vi.fn` and `vi.spyOn` used to stand in for a collaborator
  become fake implementations of its injected interface.
- **No spies on real objects (owner, 2026-12-25: "We should always inject.
  Please do not write any spying tests.").** No `vi.spyOn`, `jest.spyOn`,
  test-bootstrap `spyOn`, wrapping of an existing method or recording on a real
  host object or prototype. Every host-facing collaborator is an interface
  passed as a parameter, wired to the real implementation at the application
  entry. Tests pass fakes: well-behaved, fault-injecting (a data fault plan,
  D21a section 6) and, where order matters, recording. A migrated package
  includes fault tests for every injected interface. See
  [BR05 section 10](BR05-react-testing-dom.md#10-migration-always-inject-never-spy).
- **CWE emulation under the faults (owner, 2026-12-25: "Faults should be on top
  of our attempts to emulate CWE classes of issues and prove to the best of our
  abilities that our components do not suffer from that").** A migrated
  package's test deliverables are layered. The base is hostile-input tests for
  every CWE class that applies to each component, each labelled with its CWE,
  using the repo's `pbt` and `fuzz` where that fits, with the classes judged not
  applicable recorded with reasons. Fault-injecting fakes come on top: throw,
  reject, delay, oversized or malformed results, unavailable API. Tests cannot
  prove a class absent or the class list complete, and reports say so. See
  [BR05 section 8.1](BR05-react-testing-dom.md#81-cwe-emulation).
- **Invert the dependency instead.** Code that needs a collaborator takes a
  dependency on a narrow interface, and a factory or constructor parameter
  supplies the implementation. Production code passes the real one at the
  application boundary; tests pass a fake implementation of the same
  interface through the same factory. test-bootstrap therefore never gains
  module mocking, import interception or module-registry hooks.
- **No fake timers.** `vi.useFakeTimers`, `jest.useFakeTimers`,
  `advanceTimersByTime`, `runAllTimers` and any patching of `setTimeout`,
  `setInterval` or `Date` are out, for the same reason. Code that needs time
  takes an injected clock or scheduler interface (the `clock` capability once
  D21a provides it, a narrow interim bridge until then), and tests pass a
  deterministic fake that the test steps explicitly.
- **Isolation first, ordering second.** Each component is tested in isolation
  against fakes of its collaborators. When components are composed, tests use
  recording fakes to check that the components call each other in the right
  order; the records are the fakes' own state. test-bootstrap provides a global
  invocation sequence recorded on every `fn()` call, plus a call-order
  assertion, which a recording fake may use.

### Interim bridges

Until the lane's generator exists, CLAUDE.md rule 17 allows exactly one
thing: a hand-written, narrow, consumer-shaped interface injected as a
parameter (for example `ReadText { readText(path): string }`, never a
`FileSystem` bag), with an in-memory fake in tests. Such a bridge is
**recorded as a generation gap**, not treated as the end state:

- it is shaped after the D21 operation it will be replaced by (same names and
  argument shapes, same error taxonomy), so the generator can supersede it;
- the package lists it in its `required_capabilities.json` as a declared
  gap with the operation and the reason, and in its CHANGELOG;
- the gap is tracked in the issue for the TypeScript lane (GitHub Issues,
  per CLAUDE.md rule 9), not in a new markdown backlog.

`fs-adapter` (branch `claude/fs-adapter-fs-port`, in flight on another agent)
is the first such bridge for the filesystem. This spec does not redefine it.
Bridges are allowed to unblock a runner migration of a package that touches
the host; they are not a license to add hand-rolled DOM or fs abstractions
beyond that.

What the rule does and does not prove: see "What the gate does not prove".

## DOM requirements for the `ui` capability

The owner directive: tests must not need a real DOM, and neither `jsdom` nor
`happy-dom` is needed. The answer is [BR04](BR04-repo-owned-dom.md): code takes
a `DomPort`, tests pass its recording or hostile fake
(`typescript/dom-port`), and the repo's own `dom-core` over WebAssembly is a
later second implementation (BR04 C6, #22473). The capability declared is `ui`.
This section does not design an interface. It records **what the 43
DOM-touching packages actually use**, to be checked against `DomPort` before
those packages can leave `jsdom`.

A grep over the `src/` of the 43 packages (tests, `dist` and generated output
excluded; 18 libraries, 25 programs) counts occurrences, with the number of
packages in parentheses. The counts are textual, so they include comments and
type annotations. They size the requirement; they do not prove usage.

| API family | Occurrences (packages) |
|---|---|
| Text and children: `.textContent`, `.appendChild`, `.append`, `.replaceChildren`, `.insertBefore` | 202 (13), 179 (6), 45 (8), 11 (2), 3 (3) |
| Creating and finding: `document.createElement`, `getElementById`, `querySelector`, `querySelectorAll`, `createElementNS` | 44 (12), 38 (22), 63 (2), 3 (2), 1 (1) |
| Attributes and style: `.setAttribute`, `.dataset`, `.classList`, `.style` | 21 (7), 17 (5), 13 (4), 34 (9) |
| Events: `.addEventListener`, `.removeEventListener`, `document`/`window` listeners | 45 (14), 9 (5), 11 (8) |
| Window facilities: `requestAnimationFrame`, `matchMedia`, `devicePixelRatio`, `ResizeObserver` | 14 (5), 5 (3), 4 (3), 2 (1) |
| Canvas: `getContext`, `CanvasRenderingContext2D`, `fillRect`, `OffscreenCanvas` | 6 (3), 27 (1), 5 (2), 10 (1) |
| Storage and network: `localStorage`, `WebSocket`, `fetch` | 23 (4), 23 (3), 13 (6) |
| Rare: `customElements`/`attachShadow` (1), `MutationObserver` (1), `innerHTML` (1), `FileReader`, `Blob`, `URL.createObjectURL`, `new Image`, `indexedDB`, `chrome.*` (1 each) | |
| React: `createRoot`, `from 'react'` | 33 (17), 21 packages |

To reproduce, list the 43 packages (non-test `src/` matching
`rg -l 'document\.|window\.|HTMLElement|addEventListener'`) and count each
API with `rg -c`.

Requirements derived from the table:

- element creation, text, attributes, `dataset`, class and style
  manipulation, child insertion and removal, and selector lookup (a small
  selector subset covers the observed `querySelector` use);
- event registration with explicit unsubscription, and event dispatch in the
  simulator, with structural events instead of `instanceof` checks on browser
  classes;
- a window facility: size, pixel ratio, color-scheme query, resize
  notification and animation frames driven by a virtual clock;
- a recorded-command 2D canvas surface (the largest single API user is
  `paint-vm-canvas`), including offscreen canvases; tests assert on the
  command log, with no pixels to simulate;
- `localStorage`, `fetch` and `WebSocket` are host services, not DOM. They
  belong to the storage and network capabilities and are counted here only so
  that the packages using them are not forgotten (6, 3 and 4 packages);
- `innerHTML` (one use) is deliberately not a requirement: it is an injection
  hazard, and the caller can build nodes instead;
- custom elements appear in a single package (`mosaic-flux-webcomponent`), so
  BR04's `components` sub-port covers them; its browser adapter writes the one
  `HTMLElement` subclass at the application boundary (BR04 §5.1).

BR04 measured its port from the Mosaic web emitters only (BR04 §14), so it does
not yet cover everything above. Gaps as of 2026-12-25, recorded and not
designed here:

| Needed by these packages | In `dom-port` today |
|---|---|
| 2D canvas, offscreen canvas | no canvas port |
| `requestAnimationFrame`, `matchMedia`, `devicePixelRatio`, `ResizeObserver`, window size | none (`events` has a host target for listeners only) |
| `createElementNS` (SVG) | no namespaces |
| `insertBefore` | not in `tree`; `append` and `replaceChildren` only |
| `classList`, per-property `style` | whole `class` attribute and `setStyleText` only |

For the canvas row there is an interim narrow bridge:
`paint-vm-canvas`'s `createCanvasVM(host)` injects `Path2D`, `ImageData` and
`OffscreenCanvas` (default `globalThis`; the 2D context is already a per-call
argument) until `DomPort` gains a canvas port.

### React

21 of the 43 DOM-touching packages import React, 17 call `createRoot`, and the
19 manifests that declare `@testing-library/react` are the ones whose tests
drive components through `jsdom`. React talks to the DOM itself, so neither a
capability port nor `DomPort` helps it directly. The owner considered retiring
React and decided to keep it (see the decision after this list). The options
this spec weighed, in the order it applies them:

1. **Extract the logic.** Most visualizers are a reducer or a view-model
   wrapped in thin components. State transitions, formatting and layout math
   move to a framework-free module tested with `node:test`; the component
   becomes a render function with no logic worth testing. No new
   infrastructure; best value per hour; can start before the lane exists.
2. **Static rendering in Node.** For presentational components,
   `react-dom/server`'s `renderToStaticMarkup` runs with no DOM and tests
   assert on the markup. It cannot run effects or events. `react` and
   `react-dom` are already allowlisted.
3. **Defer to B06 Phase 4 (React to mosaic).** Interactive components that can
   only be tested with a real event loop and effects stay on
   `@testing-library/react` and `jsdom` until that migration. They keep their
   shard in the legacy inventory, so the ratchet still stops growth and the
   remainder is a named, measurable list.

How many end up in bucket 3 is not known until buckets 1 and 2 are tried; the
spec commits to measuring it at the end of the DOM-consumer waves and
reporting it to the owner (Decision 1).

**Decided 2026-12-25: keep React, and move its tests to `dom-env`.** This
replaces option 3 and Decision 1. Tests keep React and Testing Library and run
on the repo-owned DOM of [BR05](BR05-react-testing-dom.md), pilot first.
`@testing-library/*` therefore stays on the npm allowlist, so the final step of
the ratchet and of wave 5 removes `jsdom` but not Testing Library; the ratchet
script changes to match when that step is reached. Options 1 and 2 remain good
practice. `jsdom` stays in a React package until its BR05 slice lands.

`vite` remains where it builds or serves an app, as stated above.

## Wave plan

Each wave is one PR of about 10 packages, dependency chains together
(leaf-to-root, so that `file:` installs in `BUILD` work in one PR). Each PR
deletes its shards and keeps the test count equal or greater, per the reference
migration `be5e369bdb7bd` (Wave 36).

1. **Runner waves (plain packages). Can start now.** The 59 packages with no
   DOM, no `vi.*` and no direct host access: roughly six PRs. Mechanical:
   package scripts, `tests/resolve-ts.mjs`, `BUILD` and `BUILD_windows`,
   lockfile, delete `vitest.config.ts`, changelog. This is the biggest drop in
   the inventory and fixes the six recently created `vitest` manifests. They
   do not need the capability lane.
2. **`vi.*` rewrites. Can start now for packages without host access.** The 27
   packages whose tests use `vi.*`. `vi.fn` and `vi.spyOn` become fakes of
   injected interfaces, with fault tests, never spies on real objects. Fake timers become an injected clock or
   scheduler with a deterministic fake, and the 3 `vi.mock` packages are
   rewritten by adding the missing interface parameter and factory. Where the
   interface stands for a host capability, the package either takes a narrow
   interim bridge or waits for wave 3.
3. **Host-capability waves. After the lane's first slices.** The 35 packages
   with direct host access move onto the TypeScript capability lane once its
   generator and simulated fs, clock and rand land (D21a). Order: filesystem,
   then clock and randomness, then environment and process, then child
   processes, then network. A package blocked on the lane may take an
   interim bridge (above) to finish its runner migration earlier, with the gap
   recorded.
4. **DOM waves. BR04's bricks, not a D21a slice.** The `DomPort` contract and
   fakes (BR04 B1, done) and, for code that renders markup, the fragment parser
   (B2, #22462) come first. Then BR04's migration waves: E5 Mosaic hosts and
   libraries (#22483), E6 Forme and UI packages (#22484), E7 visualizer
   programs (#22485), E8 remaining apps and direct `JSDOM` imports (#22486).
   E6 to E8 wait for E5. Migrated code takes a `DomPort`, and the real browser
   adapter (B6, #22466) is wired at each app's entry file. Packages that touch
   the DOM without declaring `jsdom` are not in those waves and still need the
   same change. `@coding-adventures/window-canvas` is already off the legacy
   inventory. `@coding-adventures/paint-vm-canvas` (in E6) declares `jsdom`,
   and `DomPort` has no canvas port: until it does, the package leaves `jsdom`
   through the interim `createCanvasVM(host)` bridge above. The earlier "pilot pair" plan is withdrawn. React packages
   follow the three options above (E6 to E8 list several, and a `DomPort`
   alone does not move them); option 1 and 2 work can start earlier.
5. **Retiring the tooling.** When the legacy directory holds only deliberate
   React exceptions or nothing, remove `vitest`, `@vitest/coverage-v8`,
   `jsdom`, `happy-dom`, `@testing-library/*`, `jest`, `ts-jest` and
   `@types/jest` from the npm allowlist as each leaves (the existing
   stale-name rule requires it). Delete Dependabot npm entries for
   directories that no longer have a manifest with third-party dependencies
   (`.github/dependabot.yml`). B06 Phase 1 is done when the directory is empty
   or contains only the Phase 4 React remainder.

Waves 1 and 2 do not depend on the lane. Wave 3 depends on it. Wave 4 depends
on BR04.

## Negative controls and what the gate does NOT prove

CLAUDE.md rule 19: checks are friction, not a safety claim.

The ratchet has tests in `code/scripts/tests/test_vitest_legacy_policy.py`
that show each rule failing for the right reason: an uninventoried manifest
is rejected, a stale shard is rejected, a content mismatch is rejected,
`@testing-library/*` matches as a wildcard, non-legacy dependencies and local
`file:` edges are ignored, growth against a base ref is rejected, and a
negative control runs the same fixture with the check disabled and requires
the test to fail (so a green test is evidence the check has teeth).

What the ratchet does **not** prove:

- It inspects manifests, not what the code does. A package can drop `vitest`
  from `package.json` and still `import 'node:fs'` in `src/`. The host-port
  rule is a separate, not yet automated, check. Until that exists (static
  analysis of `src/` against the declared capabilities, per spec 13 and VER00
  section 8), review and the capability declaration carry that rule.
- It does not detect a test runner added under a name outside the legacy
  list. The existing allowlist gate does, because any new name needs review.
- It trusts the policy script's manifest discovery. A manifest outside the
  tracked set is invisible to both gates.
- A green gate says nothing about test quality. Wave PRs still must show the
  test count after is at least the count before, that no assertion was
  deleted, skipped or weakened, and that coverage did not drop.
- The simulated DOM (`dom-port`'s recording fake) is a model. It will diverge
  from a browser in cases we
  did not model (layout, focus order, IME, `contenteditable`, CSS cascade).
  The generated suites pin what the model guarantees; behavior beyond it
  is not covered, and the real browser backend is verified only by the end-to-end
  checks of the apps that use it, not by the simulator. Mobile and
  responsive acceptance (PF02) remain separate release evidence and are not
  replaced by simulated-DOM tests.
- `renderToStaticMarkup` tests check output markup, not interactions.

## Decisions required

1. **React remainder.** *Decided 2026-12-25: keep React and move its tests to
   `dom-env` (see [React](#react)).* The question as asked: accept that interactive React components stay on
   `@testing-library/react` and `jsdom` until B06 Phase 4, as named shards, or
   require their migration first.
2. **Gate placement.** Accept the sibling script, or fold it into
   `third_party_dependency_policy.py`.
3. **`vite`.** Confirm that `vite` as an app dev server and bundler is outside
   this migration.
4. **Interim bridges.** Confirm that hand-written, recorded bridges are
   acceptable for runner migrations of host-touching packages while the
   TypeScript lane is built, or require those packages to wait.
