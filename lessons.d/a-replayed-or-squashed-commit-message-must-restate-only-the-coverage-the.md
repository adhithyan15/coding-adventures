---
category: Repo policy / workflow reminders
---

# A replayed or squashed commit message must restate only the coverage the tests actually have

When a branch was replayed onto `main` as one commit, the new message summarised
the tests as covering "any extent". The refusal test it described covered only
two of the four extents. On release the message becomes the squash commit on
`main`, so the history would have recorded a test guard that does not exist.
The same replay also left documentation saying "the commit adding this section
changes only this file", which stops being true once the section arrives in a
seven-file squash.

Before writing a summary message, read each test it describes and name the
cases it really exercises. Prefer the qualification document's own wording.
Reword any sentence that describes "this commit" so it stays true after a
squash, for example "the lab-branch commit that first added this section".
