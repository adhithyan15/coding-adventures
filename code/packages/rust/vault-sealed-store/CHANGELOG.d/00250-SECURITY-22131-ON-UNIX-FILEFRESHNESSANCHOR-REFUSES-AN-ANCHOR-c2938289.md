- Security (#22131): on Unix, `FileFreshnessAnchor` refuses an anchor
  directory, epoch file or `vault-id` file that belongs to another user, is
  writable by group or others (files were not checked at all), or is a
  symlink. A mode check alone accepted another user's `0755` directory holding
  a stale epoch, which defeated VLT01 F10 rollback protection. Each is opened
  without following a link and checked on the open handle. The `.lock` file is
  opened with `O_NOFOLLOW` too. New error
  `AnchorError::InsecureFile`; a symlinked anchor directory is now
  `InsecureDirectory` (was `Invalid`). Non-Unix behaviour is unchanged.
  New Unix dependency on `chief-of-staff-daemon-secret-file` for safe
  `geteuid` and no-follow opens. Known gap, unchanged here: the anchor reaches
  the filesystem directly rather than through an injected host interface, and
  `required_capabilities.json` still declares none.
