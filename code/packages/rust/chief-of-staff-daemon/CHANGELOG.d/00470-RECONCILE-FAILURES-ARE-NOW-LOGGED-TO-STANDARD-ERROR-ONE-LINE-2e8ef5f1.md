- Reconcile failures are now logged to standard error, one line each, through
  `LineReconcileObserver` (D18R R2c, #12138). Before, a host that failed to
  inspect or stop, or a corrupt registry record, was retried silently for ever.
