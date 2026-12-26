- Bound how often one host may be restarted (D18R R2). A host that exhausts its
  budget inside the window is quarantined with `restart intensity exceeded` rather
  than restarted again; the quarantine lifts one window later.
