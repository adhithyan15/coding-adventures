## Unreleased — strict comparisons and boolean transport (CLR08)

Extend the opt-in strict entrypoint with six signed/equality comparisons and
logical bool constants, moves, parameters, calls and returns. Keep bool distinct
from i32 during validation while using normalized int32 result metadata.
Reject mixed widths, malformed comparisons and bool arithmetic. CLR11 replaces
this release's full i32 -1 workaround with canonical compact encoding.
Actual artifact tests cover both widths, truth cases, negative/high values,
comparison bytes and boolean call transport. Default source routing and gates
remain unchanged.

