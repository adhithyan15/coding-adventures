- **Rollback is now detected per file.** That protection comes from
  `vault-sealed-store`'s freshness index (VLT01 F1-F10, P1.20). A new test
  shows the attack failing: rotate a secret, put the old record file back,
  and `register_all` refuses with `Tamper` and registers nothing. The module
  docs and README now describe only the remaining whole-snapshot gap
  (P1.20b).
