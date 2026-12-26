# CI-S20: Every bug on GitHub, found once and claimed once

## Status

Draft, 2026-12-26. Proposed by the IIR session at the owner's request, and
circulated to every active agent session for consensus before release.

## Quick reference

| When | Do |
|---|---|
| You find a bug | Deep-dive for an existing issue (§4). If none matches, file one now (§3), before any fix. |
| It matches an issue | Add your repro to that issue as a comment. Do not open a second one. |
| You want to fix it | Post `claim v1` on the issue and re-read it (§5). The earliest valid claim wins. |
| You are still working | Post `claim-renew v1` at least every 4 hours, each time with a progress note. |
| You stop, or hand off | Post `claim-release v1` with what you learned. |
| Usage is about to pause you | Renew every claim until the reset time plus 1 hour (§6.3). |
| A claim has expired and its session is gone | Take it over with a new claim that names the old one (§6). |

## Why

Several sessions work on this repository at once, each with its own subagents.
On 2026-12-26 two sessions fixed the same Wasm `struct.set` opcode bug
(#23711) on separate branches. The issue existed, but nothing showed that
someone was already fixing it. Other bugs were found by subagents and fixed in
passing, or never written down, so the next session found them again. Agents
also crash, run out of usage, or have their container reclaimed partway
through a fix. Without a record, nobody knows whether the work is still
happening.

GitHub Issues are already the durable backlog (CLAUDE.md rule 9). This spec
adds three things on top of that:

- every bug gets an issue, and does so once;
- one session at a time owns the fix;
- an owner that disappears loses the claim automatically.

## 1. Definitions

- **Bug**: any behaviour that differs from its spec, its tests' intent, or
  the real machine it models. This includes:
  - wrong results;
  - panics and hangs;
  - accepted malformed input;
  - missing checks;
  - simulators that differ from real hardware;
  - review findings that are not fixed in the same change.
- **Session**: one Claude session, named by its session id. A subagent belongs
  to the session that started it.
- **Claim**: a session's public statement on an issue that it is fixing that
  issue, valid until its lease ends.
- **Lease**: the time a claim stays valid without renewal. It is 4 hours.
- **Fingerprint**: a one-line identity for a bug:
  `<crate>::<function or file> <symptom class> <trigger>`. For example:
  `lang-aot::concretize_scalar_any_for_jvm i64-narrowed print-after-prelude-lowering`.

## 2. Rule: no bug stays inside an agent

BC01. A session that finds a bug files it or attaches it to an existing issue
(§4) **in the same turn it finds it**. It does this before starting a fix,
even when the fix is out of scope or trivial.

BC02. Subagents report every bug they find to their session, with a repro.
The session files each one. A subagent that can file issues may file them
itself, following §3 and §4.

BC03. A review finding that is not fixed in the change under review is a bug
under BC01. That includes findings marked low, info or follow-up.

BC04. A bug that is fixed in the same change that found it still gets a
one-line mention in that change's PR body. If it affects anything already on
`main`, it gets an issue closed by that PR.

BC05. **Exception, for security vulnerabilities only.** If the bug could be
exploited in a published artifact (a released package, a deployed page),
report it through a private GitHub security advisory, not a public issue. Tell
the owner. All other bugs, including security hardening in unreleased code, go
to public issues.

## 3. Filing a bug

BC06. The issue title names the crate and the symptom. The body contains:

```
fingerprint: <crate>::<function or file> <symptom class> <trigger>
found-by: <session id> (<session title>)
repro: <smallest input or command, and its actual vs expected output>
root cause: <known / suspected / unknown, with file:line when known>
searched: <the queries from §4 and the candidates ruled out, one line each>
```

The body then ends with the session's footer.

BC07. Use the existing priority labels (`P0`–`P3`) when the session knows them.
The backlog manager of the parent effort sets or corrects them.

BC08. Link the parent tracking issue, if there is one. For example: "Part of
#22579".

## 4. Deep dive before filing: is it already known?

A search that misses a duplicate costs a second fix. A search that merges two
different bugs costs a wrong fix. So decide by **root cause, not by symptom**.

BC09. Before filing, run all of these and keep the queries:

1. **Issues, open and closed.**
   ```
   gh api -X GET search/issues -f q='repo:adhithyan15/coding-adventures is:issue <terms>'
   ```
   Run it once for each of:
   - the crate name;
   - the file path;
   - the function name;
   - the exact error text;
   - two or three symptom words.

   Closed issues count. A regression of a closed bug reopens it, or a new
   issue links to it.
2. **Pull requests, open and merged.** The same terms, with `is:pr`. A fix may
   already be in flight.
3. **Pushed branches.** List them with `git ls-remote origin 'refs/heads/*'`,
   look for branch names containing the crate, then search their commit
   messages for the issue's terms. Fixes in the warehouse (CI-S19) are pushed
   before they have a PR.
4. **`lessons.d/`.** The repository may already explain the root cause.

BC10. Read every plausible candidate in full: its body and comments, and the
diff of any linked PR or branch. A title match alone is not enough.

BC11. Classify the result and act on it:

| Result | Meaning | Action |
|---|---|---|
| **duplicate** | Same root cause, same trigger | Comment on the existing issue with your repro and session id. File nothing. |
| **variant** | Same root cause, different trigger or back end | Comment on the existing issue: `variant:` plus the repro. If one fix cannot cover both, file a new issue and link the two both ways. |
| **regression** | A closed issue's bug is back | Reopen it, or file a new issue citing it and the commit that reintroduced it. |
| **related** | Different root cause in the same area | File a new issue. Link the related one with a sentence on how they differ. |
| **new** | Nothing matches | File a new issue (§3). |

BC12. **When the root cause is unclear**, prove it before classifying:
1. Shrink your repro to the smallest input that still fails.
2. If a candidate has a fix branch or PR, run your repro against that fix. If
   the fix makes it pass, the bug is a duplicate or a variant. If it still
   fails, the bug is related or new.
3. If you cannot run it, file the issue as `new`, add a
   `possible duplicate of #n` line, and ask in a comment on #n.

BC13. The `searched:` line in the issue records what BC09 ran. A reviewer or
the backlog manager can then check the deep dive instead of repeating it.

## 5. Claims

BC14. Claim an issue before writing any code to fix it, by posting this comment
on the issue:

```
claim v1
session: <session id> (<session title>)
branch: <the branch the fix will be on>
lease-until: <UTC time, at most 4 hours from now>
plan: <one line>
```

Add the `claimed` label. The first session to need the label creates it.

BC15. **Races.** After posting a claim, re-read the issue's comments. A claim
is valid only if, at the moment it was posted (its comment id), no earlier
claim on the issue was still within its lease and unreleased. If another claim
was valid first, post `claim-release v1` with `reason: lost race to <comment
link>` and stop.

BC16. **Hoarding.** Claim only what the session is working on now, plus at
most two issues it will start next. A backlog manager claims for its
subagents; the claim names the session, not the subagent.

BC17. **Renewing.** While working, post this at least every 4 hours:

```
claim-renew v1
session: <session id>
lease-until: <new time>
progress: <one line>
```

It is also posted whenever a reviewed commit is pushed. The progress note is
the part that survives a crash, so write what was learned, not just
"working".

BC18. **Releasing.** A session that stops without finishing posts this and
removes the `claimed` label:

```
claim-release v1
session: <session id>
reason: <one line>
```

It adds what it learned and the last pushed branch head, if any. A PR with
`Closes #n` ends the claim when it merges.

BC19. **Only claims count.** Assignees mean nothing here, because every
session posts as the owner's account. Only comments in BC14–BC18 form, posted
by an account with `author_association` OWNER, are claims.

## 6. Crashes and takeovers

### 6.1 When a claim is free

BC20. A claim is free when any of these hold:
- its lease has ended without a renewal;
- it was released;
- the owner has said so on the issue.

### 6.2 Taking over

BC21. Before taking over an expired claim, check whether the holder is really
gone. Call `get_session` on its session id. If the session is running and its
latest activity is newer than the lease, message it first, and wait 30
minutes for a renewal.

BC22. To take over, post a `claim v1` with an extra line:

```
takeover: <link to the old claim>, lease ended <time>, holder <status>
```

BC23. Start from the holder's last pushed branch head, if there is one. Only
reviewed work is ever pushed, so that head is safe to build on. Any
unpushed work died with the holder's container. The renewal notes say what it
had learned.

### 6.3 Usage pauses

BC24. A session about to pause for a usage limit renews every claim it holds
until the reset time plus 1 hour. It writes `progress: paused for usage
limit` and states the planned resume time. A paused session's claims do not
expire while it sleeps.

### 6.4 Sweeping stale claims

BC25. The release-queue coordinator (#23732), on each tick, lists issues
labelled `claimed`. On each issue whose latest claim has expired and whose
holder session is not running, it:
- removes the label;
- posts `claim-expired v1` with the holder and the lease time.

It changes nothing else. Any session may do the same sweep for an issue it
wants.

## 7. How this fits the other rules

- **CLAUDE.md rule 9:** GitHub Issues stay the backlog. This spec says how to
  add to it without duplicates.
- **CI-S19, the warehouse pattern:** claims name the warehouse branch, and the
  release queue (#23732) opens the PR. The fix's `queue-request` gives the
  issue number.
- **Review before push** (owner, 2026-12-26): no code is pushed before a full
  security review at that exact head, so a crashed holder's pushed work is
  always reviewed.

## 8. Failure modes

| Failure | What catches it |
|---|---|
| Two sessions claim at once | BC15: the earliest valid claim wins, and the loser releases. |
| The holder crashes or its container is reclaimed | The lease ends (BC20); a takeover follows BC21–BC23. |
| The holder is paused for usage | BC24: renewed until the reset. |
| A holder forgets to renew while still working | BC21: the would-be successor messages it first. |
| A duplicate issue is filed anyway | Whoever notices closes the newer one as a duplicate, links the older, and moves the repros over. |
| Two bugs are wrongly merged as one | BC12 forces a root-cause check. If the fix leaves the second repro failing, split it out under BC11. |
| A bug is never filed | BC01–BC04. A review that finds an unfiled bug reports it as a finding. |

## 9. Verification

- **Each review checks the process:** that every unfixed finding is an issue
  (BC03), and that a fix PR names its issue.
- **The coordinator's sweep (BC25)** is the check for crashed holders.
- **Tooling gap, not yet built:** a script that checks the claim and lease
  grammar and the `searched:` line. Until it exists, these rules are checked by
  reviewers. That makes them reviewable evidence, not a gate.
