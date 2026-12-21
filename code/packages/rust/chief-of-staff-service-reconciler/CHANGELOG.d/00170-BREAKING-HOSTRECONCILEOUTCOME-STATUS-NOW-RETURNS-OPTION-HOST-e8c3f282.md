- BREAKING: `HostReconcileOutcome::status` now returns `Option<&HostStatus>`;
  it is `None` when the stored status could not be read.
