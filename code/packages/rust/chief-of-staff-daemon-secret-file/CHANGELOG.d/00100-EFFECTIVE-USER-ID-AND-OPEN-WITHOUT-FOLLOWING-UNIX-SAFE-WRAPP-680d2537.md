- `effective_user_id` and `open_without_following` (Unix), safe wrappers for
  crates that forbid `unsafe` and apply their own ownership policy; first used
  by the vault freshness anchor (#22131).
  Also `no_follow_flag`, for a caller's own open.
