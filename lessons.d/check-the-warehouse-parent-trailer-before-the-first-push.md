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
