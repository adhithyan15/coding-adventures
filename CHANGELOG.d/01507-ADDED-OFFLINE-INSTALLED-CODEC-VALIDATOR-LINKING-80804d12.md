### Added: offline installed codec validator linking

Admit one immutable source/archive snapshot, compile the installed codec in an
offline guest and link its exact output with caller-pinned validator support in
a second guest. Keep fixed extern roles, reserve all staged bytes and preserve
old compiler output limits. The larger validator profile remains bounded and
passively admits native output without executing it. Seven control groups cover
roles, drift, failures and limit isolation; actual installed linking also ran.
No authenticated build receipt or release eligibility is asserted.
