---
title: 92% of our dependency alerts came from the JavaScript toolchain
date: 2026-12-09
excerpt: Electron was never the whole problem. The npm toolchain a web or Electron app drags in produced most of our alerts, and the Electron apps paid the most. Here is the snapshot, the commands, and our response.
---

# 92% of our dependency alerts came from the JavaScript toolchain

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Most of this repository builds its own bricks, so we expected our security alerts to come from our own code. They did not. This post is about where they came from, why that is why we are retiring Electron releases, and what we are building instead. It is a snapshot: alert counts depend on which advisories exist on the day you ask, so a later run will differ.

## The alerts, with the commands

All counts below are from the GitHub API on 2026-12-01 and can be reproduced:

```
gh api --paginate \
  "repos/adhithyan15/coding-adventures/dependabot/alerts?state=open,fixed,dismissed,auto_dismissed&per_page=100" \
  --jq '.[]|[.dependency.package.name,.dependency.manifest_path]|@tsv' > alerts.tsv
cut -f1 alerts.tsv | sort | uniq -c | sort -rn        # by package
cut -f2 alerts.tsv | grep -c '^code/packages/typescript'    # by location

gh api --paginate "repos/adhithyan15/coding-adventures/code-scanning/alerts?per_page=100" \
  --jq '.[]|[.rule.id,.most_recent_instance.location.path]|@tsv' > codeql.tsv
```

- **Dependabot, all states: 6,543 alerts.** 6,055 of them (92.5%) are in nine JavaScript dev and build-toolchain packages: vite, vitest, @vitest/mocker, postcss, esbuild, source-map-js, nanoid, picomatch and brace-expansion.
- **By location:** 5,632 under `code/packages/typescript` and 854 under `code/programs/typescript`.
- **The `electron` package itself has 169 alerts (2.6%).** Electron is not the main source. The toolchain is.
- **Per app, the Electron apps are the worst**, because they bundle the whole toolchain and Electron too: todo-app 132, engram-electron 114, journal-app 130, checklist-app 90, visicalc-electron 44 (counted by manifest path under `code/programs/typescript/<app>/`; a manifest-path match on a slightly different set gave 141 for journal-app, so treat per-app figures as approximate).
- **CodeQL, which scans our own code: 244 alerts, none in an Electron path.** They are things like `go/unsafe-quoting` (48), `py/incomplete-url-substring-sanitization` (48), `go/incorrect-integer-conversion` (35) and `js/polynomial-redos` (30).

So the framing "Electron is bad" is wrong. The accurate version is that the npm toolchain a web or Electron app drags in produced about 92% of all dependency alerts in a repository that otherwise builds its own parts, and Electron apps pay the most per app.

Three pull requests show what that looked like in practice. **#5693 (2026-06-14)** resolved 55 alerts (44 esbuild, 9 vitest, 2 postcss; 9 critical), across about 45 lockfiles; most vulnerable versions were stale snapshots of sibling `file:` packages baked into other lockfiles. **#15839 (2026-09-23)** took the repository from about 600 open advisories to zero across 490 lockfiles; 2,568 of the 2,571 matching entries were development dependencies. **#11876 (2026-08-17)** is the one Electron-specific case: Electron's own install step depended on `extract-zip`, which had a symlink path-traversal advisory (GHSA-jmr9-qjv8-65gv) and no upstream fix. The only way out was an Electron major bump, from `^39.8.5` to `^43.4.0`, in all five Electron apps at once (visicalc-electron, todo-app, journal-app, engram-electron and checklist-app), because Electron 42.4.0 and later replaced `extract-zip` with an internal package.

## What the lockfiles say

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

## What we are doing about it

**Mosaic native hosts on a shared Rust core.** Mosaic is a UI description layer that compiles to native hosts over one shared Rust core. #18368 (2026-10-26) retired the Electron Journal release: `release-journal.yml` now releases the Mosaic Journal as a web bundle, a Qt Linux build and a Compose Linux build, with a `SHA256SUMS` file and the extracted archives launched in CI. The old TypeScript Electron Journal still builds, and nothing releases it. The same PR lists what is not shipped yet: SwiftUI, Flutter desktop and XAML hosts, macOS and Windows native builds, mobile, signing and installers. #16000 (2026-09-25) removed the standalone Checklist Electron app and its release workflow; checklists now live in Trestle.

**A dependency-free TypeScript test runner.** Much of the toolchain count is the test stack: vitest and @vitest/mocker alone account for 1,347 alerts. #18739 (2026-10-30) added a dependency-free TypeScript test runner path, and dozens of per-package "Migrate ... tests to node:test" PRs followed from 2026-10-30 to 2026-11-11 (for example #18637, #18949 and #19140), with #19101 (2026-11-10) restoring dependency-free SHA-1 tests. #20393 later moved todo-app and journal-app off vitest.

**Venture, as the long-term embeddable engine.** Venture is our own browser engine, but not a Chromium rival. The goal is a small, embeddable engine that is highly conformant and exhaustively validated, written in Rust for memory safety, that can sit inside help viewers, kiosks and in-app documentation. It climbs the web's history one era at a time, starting with the early-1990s web (HTTP/0.9 to 1.0 and HTML 1.0 to 2.0), and each rung is gated by conformance evidence before the next is attempted. The JavaScript engine follows the same rule: small, test-suite gated, aimed at embedding rather than at V8 parity.

## Why this is a supply-chain decision

Every dependency is a stranger with commit access to our machines. A web or Electron app brings a large, fast-moving tree of strangers, and #11876 showed the worst failure mode: a vulnerable dependency with nobody upstream to fix it, forcing a coordinated major version bump across five apps at once. Native hosts over a Rust core mostly replace that tree with the platform toolkit plus crates we own, which is the first doll in the nesting-doll defence from earlier this week.

We have not finished the job, and the table above shows where: Engram and Todo still have Electron hosts, and we have not yet produced a clean before-and-after alert count per app. When we do, it will be computed from the lockfiles at the before and after commits, with the commands in this post.
