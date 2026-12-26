---
category: Cross-platform & Windows BUILD_windows
---

# D174's 'Windows Git parent' is the repository's .git directory, not the checkout's parent directory

Issue #21681 read the refusal `Windows Git parent permits untrusted lease
namespace modification` as a complaint about the checkout's parent directory,
and proposed protecting that. It is about the Git common directory: the
repository's `.git` (or, in a linked worktree, the directory it points to).
"Parent" means the parent of the lease directory `vos-d174-locks`.

How to tell: follow the argument, not the message. `_git_common_directory` in
`code/scripts/warrant_prebuilt.py` resolves the path, hands it to
`WindowsPackageLease` as `common_dir`, and `_common_policy` in
`warrant_lease_windows.py` judges that directory's DACL. No check looks at the
ACL of the checkout or anything above it, although `grant=inherited` means the
entry may have come from there.

The CI fix is one Windows step in ci.yml's `build` job that prints `icacls` for
`.git`, removes inherited entries and grants only the current user, SYSTEM and
Administrators. The lease policy is unchanged. When a refusal names a
directory by its role, find the variable in the code before changing any ACL.
