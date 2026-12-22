- Explicit `ToolApprovalGrant` support so approval-required calls can be replayed
  through the same validated runtime path while stale or mismatched grants are
  rejected before handler execution.
