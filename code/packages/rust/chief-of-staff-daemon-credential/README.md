# chief-of-staff-daemon-credential

Race-resistant owner-only local credential persistence for the D18 Chief daemon.

`load_or_create_credential` accepts one bounded absolute path whose parent already
exists. It loads a canonical 64-byte lowercase-hex credential or creates one under
the absent file name without ever truncating or replacing an existing object. Returned secret
text is wiped on drop.

The Unix implementation walks from `/` with directory file descriptors and
`openat(O_NOFOLLOW)`. Existing files must be regular, owned by the effective user,
and grant no group/world access.

### The directories (Unix)

Before anything is read or created, every directory from `/` to the credential's
own directory must be:

- owned by the effective user or root, and
- not writable by group or others. A sticky directory *above* the credential's
  directory, such as `/tmp`, is the one exception; the credential's directory
  itself never is.

Ancestors are checked because whoever can write one can rename the directory
below it and put their own in its place. The walk and rules come from
`chief-of-staff-daemon-secret-file` (`open_protected_parent`), so the two crates
share one policy. A refusal is `UnsafeParentDirectory`, saying whether the
directory or an ancestor failed, and on ownership or write bits. No path appears
in the message.

An existing install whose directory is group-writable (common with umask `002`)
is now refused. Run `chmod go-w` on the directory, and on any ancestor that is
writable and not sticky, then restart. Extended ACLs that the mode bits do not
reflect are not inspected.

Windows does **not** yet check who may change the credential's directories; only
the file's own owner and DACL are verified.

### Publication (Unix)

The final name only ever holds a complete `0600` credential:

1. Create `.<name>.tmp-<pid>-<n>` in the same directory (`O_CREAT | O_EXCL`,
   mode `0600`).
2. Write the credential and `fsync` it.
3. `linkat` it to the final name. This never replaces an existing file; a creator
   that loses the race loads the winner's credential.
4. `unlinkat` the temporary name and `fsync` the directory.

The temporary name is removed on every error path. The parent directory must be on
a filesystem with hard links; without them creation fails with `AccessFailed`, and
there is no non-atomic fallback.

### Recovery

`IncompletePublication` means the file at the final name has mode `000`. Older
versions of this crate created the final name first and could leave it that way
after a failed write or a crash. The adapter never removes or overwrites it:
remove the file and restart.

A crash or power loss during publication can leave a `.<name>.tmp-*` file. It is
owner-only and never read, and the adapter does not scan for or delete it. It may
hold a credential (possibly the live one, as a second hard link), so remove it
when no daemon is starting, and in any case when rotating the credential.

The Windows implementation holds every ancestor directory without delete sharing,
rejects reparse points, and supplies an explicit protected security descriptor to
`CreateFileW(CREATE_NEW)`. The descriptor contains exactly one allow ACE for the
current token user. Existing files must have the same owner and protected one-ACE
DACL; inherited directory permissions are never trusted.

## Dependencies

- chief-of-staff-daemon-policy
- chief-of-staff-daemon-secret-file (Unix: the checked directory walk)
- coding-adventures-zeroize

## Development

```bash
# Run tests
bash BUILD
```
