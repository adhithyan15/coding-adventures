- `ChiefControlPlane` gains `reconcile_scheduled` (by default the same as
  `reconcile_once`), and `DaemonApi::reconcile_scheduled` exposes it to the
  daemon's scheduler (D18R R2c, #12138).
