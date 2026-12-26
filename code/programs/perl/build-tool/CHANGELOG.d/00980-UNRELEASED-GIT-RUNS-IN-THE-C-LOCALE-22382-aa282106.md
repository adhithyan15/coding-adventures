## Unreleased - git runs in the C locale (#22382)

- Git's environment now sets `LC_ALL=C`, as the Go build tool's does
  (`go/source-control-git`): messages are untranslated and sorting is by byte,
  whatever the operator's language. It was the one variable Go passes that
  this port did not.
- A comment in `GitExec.pm` claimed the identity check catches a hard link. It
  does not: it compares the root with the directories above the program. A hard
  link from outside the checkout is out of scope, as in the other ports.
