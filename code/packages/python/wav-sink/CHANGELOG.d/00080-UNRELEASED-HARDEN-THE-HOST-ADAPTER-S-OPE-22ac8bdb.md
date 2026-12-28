## [Unreleased] - Harden the host adapter's open

- CWE-367: opens use `O_NONBLOCK`, so a FIFO swapped in after the check is refused instead of hanging the program. Blocking mode is restored after `fstat`.
