- `invoke_for_agent` now enforces each tool's declared tier: Tier2-and-above
  tools (only `pair_bridge` and `complete_pairing` today) need an approval
  grant from an injected `ToolApprovalProvider`, set with
  `SmartHomeToolBridge::with_approval_provider`. The default
  `DenyAllToolApprovals` fails closed with `ToolApprovalRequired`.
