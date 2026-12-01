---
category: Repo policy / workflow reminders
---

# Verify delegated commits in the delivery checkout

During HWEB39 documentation integration, the routing agent reported a clean
Git view at commit `79ffbd9b`. In the authoritative delivery checkout, we
observed `HEAD` at `e447bb1a` and the four expected routing files unstaged.
The reported commit's parent was `5c6b023c`. These Git views differed; we did
not determine why. We compared the four working-file blobs and patch ID,
confirmed they matched the intended routing change, then integrated those
verified files on the authoritative chain as `7ffffe98df`.

After any delegated index handoff, verify exact commit ancestry from the
authoritative consumer checkout. Check its `HEAD`, status, parent, and changed
paths there. A clean worktree in another view does not establish that the
consumer branch contains the delegated commit. If the commit is absent, compare
the intended file blobs or patch ID against the authoritative working files
before integrating them. Integrate only the verified patch, and do not reset,
restore, or check out over the shared tree while other edits may be unstaged.
