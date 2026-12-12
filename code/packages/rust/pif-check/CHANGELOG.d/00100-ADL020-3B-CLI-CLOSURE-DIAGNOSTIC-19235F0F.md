# ADL-020.3b checked-goal closure diagnostic

Adds the opt-in `--dependency-closure CLAIM-ID` field to the strict control-binding diagnostic.
It summarizes only a uniquely selected, already checked final-Claim goal and reports bounded
zero-inclusive per-file counts across all seven kernel declaration kinds. Without the option,
the existing diagnostic report remains unchanged. This adds no authentication, certificate, or
authorization behavior.
