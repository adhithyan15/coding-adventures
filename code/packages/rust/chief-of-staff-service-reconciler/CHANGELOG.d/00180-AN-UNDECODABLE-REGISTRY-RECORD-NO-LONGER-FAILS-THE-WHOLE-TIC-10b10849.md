- An undecodable registry record no longer fails the whole tick (D18R R2a,
  #12137). The reconciler walks `ServiceRegistry::list_entries`: a corrupt
  record for a readable host name becomes a `ReconcileAction::Failed` outcome, a
  record with an unusable key is reported in `ReconcileReport::unreadable_records()`.
  Neither starts or stops a host, and no record contents are echoed.
