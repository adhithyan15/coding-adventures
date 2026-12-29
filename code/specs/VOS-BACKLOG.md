# VOS delivery backlog -- moved to GitHub Issues

**Status:** retired on 2026-12-26, moved to GitHub Issues. Do not add rows here.

The queue, the Priority order and the restart proposals are in the epic,
[#23434](https://github.com/adhithyan15/coding-adventures/issues/23434). Open items are issues labelled [`vos`](https://github.com/adhithyan15/coding-adventures/issues?q=is%3Aopen+label%3Avos), as repo policy
requires (`CLAUDE.md` rule 9). The last full version of this file, with every
row, the Priority order and the decision log, is
[`VOS-BACKLOG.md@5af50bbc46`](https://github.com/adhithyan15/coding-adventures/blob/5af50bbc46eaa021112e2e1fcdb692915d5af04b/code/specs/VOS-BACKLOG.md).

The delivery rules below still apply. They are written for
[VOS00](VOS00-verified-os-program.md), the verified OS program. Reconcile
fetched `origin/main` and open PRs before selecting each item.

## Delivery rules

* One bounded change per PR.
* The spec is committed before tests and code.
* A security sub-agent review runs before every push.
* Babysit each PR to green, then enable squash auto-merge.
* After every merge, reprioritize: safety and correctness first, then missing
  validation, then critical-path prerequisites, then independent extensions.
* File every discovery as an issue labelled `vos` the moment it is found, with
  its source. Do not leave a found defect in a PR's follow-up list.
* Late items that hide large machine work (a PDP-11 MMU, an S/370 privileged
  slice, an Atlas or AGC simulator) are split into several PRs when scheduled;
  they are never one item's worth of work.
* **Serial execution (owner, 2026-11-16).** Work proceeds one item at a time, in
  the Priority order recorded in the [epic](https://github.com/adhithyan15/coding-adventures/issues/23434). New work is filed as an issue
  and given a place in that order before anyone starts it; no item is started
  out of order without a recorded decision.
* The S-series teaching crates, including `os-kernel` (S07), are not touched.
  New crates use the `vos-*` and `emu-*` prefixes.

## Decision log

The decision log up to 2026-12-26 is history and stays in the
[last full version](https://github.com/adhithyan15/coding-adventures/blob/5af50bbc46eaa021112e2e1fcdb692915d5af04b/code/specs/VOS-BACKLOG.md#decision-log). Record new decisions as comments on the
[epic](https://github.com/adhithyan15/coding-adventures/issues/23434), and in the spec that owns the subject.

## Backlog rows and `vos.toml` excuses

`vos-link` still accepts an `excused-controls` reason only when it is an `open`
or `queued` row of this file (VOS04 section 5.6). This file now has no rows, so
any new excuse is refused. No crate declares one today. Teaching the check about
issues is tracked in [#23529](https://github.com/adhithyan15/coding-adventures/issues/23529).
