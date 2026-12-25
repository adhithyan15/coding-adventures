## Unreleased - gitexec tests on macOS

### Fixed

- Tests only. "git gets no descriptor the build tool inherited" accepts
  either outcome that proves the descriptor was closed: on Linux git skips an
  include of `/dev/fd/N` that is ENOENT and answers; on macOS fdescfs answers
  EBADF, which git treats as fatal ("Bad file descriptor"). It still fails if
  git read the inherited line ("bad config") or blocked on it.

