- `VaultDirectRequest` carries `requesting_user_id` as well as the agent, since
  one vault instance may serve several users and an adapter otherwise cannot
  tell whose session asked.

### Known gaps as of 0.1.0

These describe the state at 0.1.0, and are kept as a record of what that
release did not do rather than as a current statement.

The first has since been *partly* closed: `allowed_agents` and `allowed_mode`
ship in the vault runtime (VLT06, PR #11982). `privilege_tier` is still recorded
and read by nothing, and the tier and capability checks are still per-tool and
run once at registration -- so a `privilege_tier` on a registered secret is not
a control.

