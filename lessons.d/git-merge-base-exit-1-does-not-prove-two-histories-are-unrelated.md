---
category: Security boundaries
---

# git merge-base exit 1 does not prove two histories are unrelated before git 2.45

The Go git adapter (`go/source-control-git`, issue #21781) answered a
failed `FROM...TO` diff by asking `git merge-base FROM TO`. If git exited 1
with no output, the adapter treated the two revisions as unrelated and
compared the two tips directly. Security review showed that this fails
open. Before git 2.45, `paint_down_to_common` treats a commit it cannot
read (a deleted loose object, a damaged pack) as having no parents. It
prints `error: Could not read <oid>` and also exits 1. The direct diff then
silently dropped every change that `To` shares with `From`'s later
commits. Reproduction on git 2.43:

- main is c1-c2-m1-m2-m3 and the branch is c2-b1;
- b1 and m3 both add the same file;
- with m1's loose object deleted, the adapter reported only main's other
  edit.

The fix needs positive proof before the fallback runs:

- `rev-list --count --end-of-options FROM TO --` walks both histories in
  full and exits 128 ("Failed to traverse parents") on a missing commit;
- the direct diff runs only on exit 0 with a bare count;
- the Runner reports whether git wrote anything to stderr (`Result.Quiet`),
  and both checks require silence;
- the production Runner returns stdout on a non-zero exit. It used to drop
  it, so the "printed nothing" check passed vacuously everywhere except
  with the scripted test Runner.

What to do differently:

- Treat a git exit status as proof only if git documents it as proof, and
  check what older gits do on damaged input.
- When a fallback widens or changes the question, prove the precondition
  independently, or fall back to the conservative answer.
- Test the rule against a real damaged repository, not only scripted
  output.
- Check that the production Runner and the scripted Runner both honour
  every field the adapter's decision depends on.
