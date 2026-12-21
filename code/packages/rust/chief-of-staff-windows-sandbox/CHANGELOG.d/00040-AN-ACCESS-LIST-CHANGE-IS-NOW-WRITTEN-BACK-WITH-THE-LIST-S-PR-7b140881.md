- An access-list change is now written back with the list's protection
  as it was (`PROTECTED_` or `UNPROTECTED_DACL_SECURITY_INFORMATION`,
  from the descriptor's control bits). Writing a DACL with neither flag
  could leave a protected list, such as an owner-only file's, inheriting
  its directory's entries again. That would widen access beyond the one
  entry asked for. It mattered little for the image, whose list
  inherits, but it would have for a granted file.
  - New test: `a_protected_list_stays_protected_through_a_grant`.

### Changed

