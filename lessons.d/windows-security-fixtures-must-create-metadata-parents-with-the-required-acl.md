---
category: Cross-platform & Windows BUILD_windows
---

# Windows security fixtures must create metadata parents with the required ACL

A D174 diagnostic-retention test created its temporary `.git` directory with
ordinary `mkdir()`. On Windows, that inherited ACL granted an untrusted
principal enough access to modify the lease namespace, so the real lease policy
refused it before the retention assertions ran. The refusal was correct; the
test fixture did not meet its stated metadata-parent contract.

When a test exercises a security-checked Git metadata parent, give the fixture
an ACL that satisfies the common-directory policy. In this case the existing
protected current-user-only creation pattern is appropriate. On Windows use
the native secure directory-creation helper and its exclusive-create mode; on
POSIX keep the ordinary fixture creation expected by that platform's policy.
Then run the real lease and ACL checks. Do not mock the policy, repair
inherited permissions after creation, allow extra temp-directory principals,
skip the test, or weaken the production guard. The production common-directory
policy can allow trusted ownership and ordinary read grants; it does not
require every Git metadata directory to use the private control-node DACL.
This concerns ACL inheritance, not temp-path canonical spelling.
