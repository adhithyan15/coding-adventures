---
category: Repo policy / workflow reminders
---

# A </dev/null on the command after a pipe replaces the pipe, so git commit -F - gets an empty message

**What went wrong.** To stop commands waiting on a terminal, `</dev/null` was
added to every command, including `{ ...; } | git commit -qF - </dev/null`.
The redirection wins over the pipe, so git read nothing and printed
`Aborting commit due to empty commit message.` The next command still ran, so
the staged files were nearly swept into a later commit. In the same session a
`cat > file` with no input at all hung until it was stopped.

**Do differently.** Never redirect stdin on a command that reads it from a
pipe. After a scripted commit, check `git log --oneline -1` shows the new
subject before staging the next change.
