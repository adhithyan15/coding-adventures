# chief-of-staff-daemon-secret-file

Race-resistant owner-only secret-file loading for D18 production adapters.

`read_owner_only_secret` accepts one bounded absolute path and an exact non-zero
byte length. It rejects linked or non-regular objects, foreign ownership, broad
access controls, missing or overlong content, and parent-directory link traversal.
The bounded result is always returned in a zeroizing allocation.

Unix walks from `/` through directory file descriptors, opens every component with
`O_NOFOLLOW`, and requires the final file to belong to the effective user with no
group or world access. Windows holds every ancestor without delete sharing, rejects
reparse points, and requires a protected DACL containing exactly one allow ACE for
the current token user.

For a broker's keys (D18S P2.6d, P2.8b-1), `open_owner_only_secret` opens a key
under the same policy without reading it, so the handle can be inherited, and
`read_owner_only_secret_from` checks the policy again on that handle before
reading exactly the key. `check_owner_only_directory` checks a directory that
holds secrets: on Unix the user's alone, on Windows owned by and open only to the
user, SYSTEM and Administrators. All three work on Unix and Windows.

`open_public_material` (Unix only) is for files anyone may read but only this
user or root may change, such as trusted public keys and the daemon config. The
file and every directory from `/` to it must be owned by the effective user or
root and not writable by group or other; a sticky directory above the file's own
parent (such as `/tmp`) is the one exception. It makes the same no-follow walk as
the secret loaders. Extended ACLs that the mode bits do not reflect are not
inspected.

`open_protected_parent` (Unix only) makes the same walk and applies the same
directory rules, but stops at the parent and returns its descriptor with the
entry's name. It is for an adapter that reads or creates the entry itself, such
as `chief-of-staff-daemon-credential`, so that the two share one directory
policy. Its error says whether the parent or an ancestor failed, and whether the
owner or the write bits did.

For crates that forbid `unsafe` and apply their own policy, such as the vault's
freshness anchor, Unix also has `effective_user_id`,
`open_without_following`, which refuses a symlink as the final component, and
`no_follow_flag` for a caller's own open.

The package only reads existing operator-owned files. It never creates, repairs,
rewrites, logs, or exposes secret content through its errors.

The one exception is test-only: with the `test-support` feature,
`write_test_secret` creates a file under exactly this policy, so other crates'
tests can feed secrets to a loader built on this one (on Windows, `std` cannot
set the DACL). Production builds never enable it.

## Development

```bash
bash BUILD
```
