---
category: Repo policy / workflow reminders
---

# Check the warehouse parent trailer before the first push

The TypeScript lexer layout branch was pushed after its security review and
history scan. Release preflight then refused it because its first commit had no
`Warehouse-Parent` trailer. The source changes could be reused, but the branch
needed a reviewed replay under a new name.

Before the first push, read the branch's first real commit for its
`Warehouse-Branch` and `Warehouse-Parent` trailers. Compare the parent with
the full base SHA from Git. The warehouse push and release preflight check
different things, so a successful push does not establish queue eligibility.

A later DS/VER release branch had the correct full SHA but wrote
`Warehouse-Parent: origin/main@<sha>`. CI-S19 preflight treats the text before
`@` as a branch name; it therefore looked for a merged PR for `origin/main` and
stopped with `parent origin/main has no merged PR`. For a branch rooted at main,
write `Warehouse-Parent: main@<full sha>`, not the remote-tracking ref. Check
this exact grammar and the `Warehouse-Branch` trailer on every commit before
the first warehouse push, then run release preflight on the reviewed remote
head before posting a queue request.
