---
title: Why we're replacing Electron
date: 2026-12-09
excerpt: Our security alerts kept arriving from dependency trees we did not write. Here is what the lockfiles say, what they cannot say, and what we are building instead.
---

# Why we're replacing Electron

When we asked where our security alerts came from, the answer was almost never our own code. It was dependency trees: tools we install to build and test, and frameworks we ship inside. Electron sits at the centre of that story for us, and this post explains why we are retiring Electron releases, with the measurements we could make and a plain statement about the ones we could not.

## What the alerts actually were

Three pull requests tell the story.

**#5693 (2026-06-14)** resolved 55 open Dependabot alerts at once: 44 for esbuild, 9 for vitest, 2 for postcss, with 9 rated critical. All of them were npm development and build-tool dependencies across about 45 lockfiles. The PR's root-cause note is the interesting part: most vulnerable versions were stale snapshots of sibling `file:` packages baked into other packages' lockfiles, so fixing a package did not fix its consumers.

**#11876 (2026-08-17)** is the Electron-specific one. Electron's own install step depended on `extract-zip`, which had a symlink path-traversal advisory (GHSA-jmr9-qjv8-65gv) and no upstream fix; the latest release was still vulnerable. We could not patch around it. What fixed it was an Electron major bump, from `^39.8.5` to `^43.4.0`, in all five of our Electron apps (visicalc-electron, todo-app, journal-app, engram-electron and checklist-app), because Electron 42.4.0 and later replaced `extract-zip` with an internal, dependency-free package.

**#15839 (2026-09-23)** took the repository from about 600 open advisories to zero across 490 npm lockfiles. By its own count, 2,568 of the 2,571 lockfile entries that matched an open advisory were development dependencies.

We should correct the version of this story we had been telling ourselves. We had said that most alerts came from Electron apps. The evidence is broader and less flattering to the whole npm ecosystem: most came from development-tool trees (vitest, nanoid, postcss, esbuild), and Electron was the clearest case where we had no available fix and had to replace a framework instead of bumping a patch.

## What we measured

A lockfile count is not the size of what ships, but it is a fair measure of how much third-party code is installed, and run through install scripts, on every developer and CI machine. We counted entries in each app's `package-lock.json` that resolve from an https registry URL, and registry crates in each Mosaic app's `Cargo.lock`.

```
# npm: third-party packages (runtime vs dev) at a pinned commit
git show <commit>:<path>/package-lock.json | python3 -c '
import json,sys; d=json.load(sys.stdin); tp=dev=0
for k,v in d["packages"].items():
    if k and not v.get("link") and str(v.get("resolved","")).startswith("https://"):
        tp+=1; dev+=bool(v.get("dev"))
print(tp, tp-dev, dev)'

# Rust: registry crates reachable from the shared core, via Cargo.lock
# (breadth-first walk of each [[package]] "dependencies" list from journal-mosaic-app)
```

Results, with the commits they came from. `origin/main` was `43904daec3`.

| App | Electron lockfile | Third-party npm packages (runtime / dev) | Mosaic replacement | Its third-party dependencies |
|---|---|---|---|---|
| Checklist (retired in #16000) | `2f59a9b763` (parent of the retirement) | 464 (3 / 461) | Trestle: `task-core` plus `mosaic-pkg-checklist` | Not measurable on its own: no standalone lockfile |
| Journal (Electron release retired in #18368) | `29ec74054d` (parent of #18368) | 459 (3 / 456) | Mosaic Journal | Shared Rust core `journal-mosaic-app`: 26 crates reachable in `Cargo.lock`, 16 from the registry (serde, serde_json, num-bigint and its helpers, and syn/quote/proc-macro2 for derives). The web host has its own npm lock: 176 (5 / 171). Qt and Compose hosts: not measured here |
| Engram (not retired) | `origin/main` | 311 (0 / 311) | Mosaic Engram, which still has an Electron host | That host's lock holds 585 packages (5 / 580), so Engram has not got smaller yet |
| Todo (not retired) | `origin/main` | 409 (3 / 406) | none yet | n/a |

Two things stand out, and neither is the headline we would have liked.

First, almost every package is a development dependency: 461 of 464 for Checklist, 456 of 459 for Journal. The lockfile count mostly measures build tooling, which is exactly the surface the alerts above came from, but it does not measure what a user downloads. An Electron release ships Chromium and Node; neither appears in a lockfile, and we have not measured their size or alert history, so we are not putting a number on that.

Second, the replacement is not a clean "after" number. The Mosaic apps' `Cargo.lock` files belong to compile-check harnesses that also pull in test and render tooling (the Task app's lock reaches 87 registry crates, which is not a fair comparison with anything). That is why the Journal row uses the closure of the shared core instead, and why the Qt and Compose host dependencies are listed as not measured. We would rather leave a cell empty than fill it with a number we cannot defend. The retirement is also uneven: Checklist and Journal's Electron release are done; Engram and Todo are not.

## What we are building instead

Mosaic is a UI description layer that compiles to native hosts over one shared Rust core. The point of the Journal release in #18368 (2026-10-26) is concrete: `release-journal.yml` now releases the Mosaic Journal as a web bundle, a Qt Linux build and a Compose Linux build, with a `SHA256SUMS` file and the extracted archives launched in CI. The old TypeScript Electron Journal still builds, and nothing releases it. The same PR lists what is not shipped yet: SwiftUI, Flutter desktop and XAML hosts, macOS and Windows native builds, mobile, signing and installers. #16000 (2026-09-25) removed the standalone Checklist Electron app and its release workflow; checklists now live in Trestle.

On the web side we are building Venture, our own browser engine, but not as a Chromium rival. The goal is a small, embeddable engine that is highly conformant and exhaustively validated, written in Rust for memory safety, that can sit inside help viewers, kiosks and in-app documentation. It does not try to leap from 1993 to the modern web. It climbs one era at a time, starting with the early-1990s web (HTTP/0.9 to 1.0 and HTML 1.0 to 2.0), and each rung is gated by conformance evidence before the next one is attempted. The JavaScript engine follows the same rule: small, test-suite gated, aimed at embedding rather than at V8 parity.

## Why this is a supply-chain decision

Every dependency is a stranger with commit access to our machines. Electron brings a large, fast-moving tree of strangers, and #11876 showed the failure mode: a vulnerable dependency with nobody upstream to fix it, forcing a coordinated major version bump across five apps at once. Native hosts over a Rust core mostly replace that tree with the platform toolkit plus crates we own, which is the first doll in the nesting-doll defence from earlier this week.

We have not finished the job, and the table above shows where: Engram and Todo still have Electron hosts, and we have not yet produced a clean before-and-after alert count per app. When we do, it will be computed from the lockfiles at the before and after commits, with the commands in this post.
