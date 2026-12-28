---
category: Repo policy / workflow reminders
---

# A request to push for durability never waives the security review

**What happened (2026-12-26, about 21:15–21:30Z).** Usage looked like it might
run out, and containers could close with work still in them. The owner asked
sessions to push all branches up. The coordinator pushed two branches after
only a secret scan and a check of what a branch push would trigger, with no
full security review:

- KILN22 slice 4b, a pilot evidence ratchet in Go;
- HLD01 A0a, a host-import checker in Python.

The owner's response, verbatim:

> Just because I had asked you to push doesn't mean you get to YOLO on security
> reviews. So, please review any code before you push

**What it cost.** The HLD01 review, run afterwards, found a MEDIUM fail-open in
code that was already published. The checker ended a `//` comment only at `\n`,
but `\r`, U+2028 and U+2029 also end a line. Code following one of those was
therefore executable code that the checker read as comment and never saw. The
same review found a ReDoS and a regex-literal confusion.

**How it ended.**

- HLD01: the MEDIUM and LOW findings were fixed on the same branch, and two
  delta reviews passed. Before the branch was queued, the reviewed head
  `bdfcda62be7` replaced the unreviewed one on origin.
- KILN22 4b: its full review then passed with one INFO, so the unreviewed head
  turned out to be clean. Being clean afterwards does not justify pushing
  first: nobody knew it was clean when it was published.

**Why "it is only a backup" is wrong.** It helps to picture a push not as
saving a file but as printing it. This repository is public, so a branch push
publishes the code the moment it lands, whether or not a pull request exists.
Nobody has to merge it for someone to read it, and deleting the branch later
does not reliably take it back.

**Rule.** Every push of every head needs a passed full security review at that
exact head. Urgency, backups, usage limits and "push everything" do not change
that. A request to push says *what* to preserve, not which checks to skip.

- A secret scan and a trigger check are not that review. Neither one reads the
  code for the way it fails.
- When time is short, commit locally and review first. A local commit plus a
  scratchpad note is the durable step; an unreviewed push is not. (A closing
  container can lose both. That risk does not justify publishing unread code.)
- If a head was pushed unreviewed, review it right away, push the fixes, and do
  not enqueue it until the review passes. A later review repairs the branch; it
  does not undo the publication.

**See also.**

- `CLAUDE.md`: "Before pushing code, always run `/security-review`".
- CI-S22, the bug-claims spec, BC27 ("Security reviews are not negotiable") and
  BC31 (no push before a passing review covers that exact head). At the time of
  writing it is on a branch and not yet on `main`.
- `a-security-review-runs-before-the-push-even-for-a-one-line.md`: small size
  is not an exemption either.
