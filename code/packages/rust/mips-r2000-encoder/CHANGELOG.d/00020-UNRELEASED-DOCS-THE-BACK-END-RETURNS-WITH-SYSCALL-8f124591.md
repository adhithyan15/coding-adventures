## Unreleased — docs: the back end returns with SYSCALL

Docs only: `mips-r2000-backend` ends its output with `SYSCALL`, not
`RET_WORD` (`JR $ra`) (#23041).
