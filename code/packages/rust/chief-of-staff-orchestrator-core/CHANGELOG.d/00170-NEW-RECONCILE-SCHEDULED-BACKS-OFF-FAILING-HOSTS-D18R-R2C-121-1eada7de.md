- New `reconcile_scheduled` backs off failing hosts (D18R R2c, #12138).
  `reconcile_once` is the operator's tick: it forgets that history and attempts
  every host. Registering, reloading, deregistering, setting desired state and
  wiring a pipeline forget it for that host. `TrustRequestContext`, named by the
  wiring-authorizer traits, is re-exported.
