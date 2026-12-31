# MX04 — Quiescent placement preference

`PlacementPreference` maintains a preference for one caller-defined workload
and one flight at a time. The caller supplies stable placement IDs and a
complete snapshot of feasible candidates with comparable observed serial
costs. An omitted placement is unavailable for that boundary. A measured
zero is a valid cost. Candidate identities stay bound to the same placements
within a controller's lifetime.

The controller processes inert inputs and chooses an ID. The caller owns
planning, capacity checks, measurements, dispatch, and optimizer commits.
Admitting a placement records a pin for the work the caller is about to
attempt. It grants no reservation or claim that execution has occurred.

## Preference at an admission boundary

Admission during any live pin returns Busy without inspecting candidates or
changing state. At an idle boundary, duplicate IDs are rejected in encounter
order before choosing. An empty candidate list refuses admission and clears
the previous preference and challenger. A nonempty valid snapshot can issue
a new pin only if the next ticket generation is representable.

Rank feasible candidates by observed cost, then ascending placement ID.
Without a prior preference, choose the best candidate. If the prior
preference is unavailable, choose a feasible alternative immediately.
Neither choice waits for the optional performance threshold.

A feasible incumbent remains preferred on a cost tie. A strictly cheaper
challenger must also reach the configured relative improvement, expressed
in basis points from 0 through 10,000, at the inclusive threshold:

```text
challenger_cost * 10,000 <= incumbent_cost * (10,000 - minimum_basis_points)
```

Compare using wide integer arithmetic. Switch on the configured nonzero
number of consecutive qualifying admitted boundaries for the same challenger.
A different challenger restarts the count. A boundary with an incumbent that
is cheapest or an insufficient margin clears the streak. Initial and forced
choices and successful performance switches also clear it. This streak counts
admitted comparable boundaries, including when the caller reuses data. It does
not claim independent hardware samples.

## Pin and disposition

Each successful admission issues an opaque ticket scoped to the controller's
private identity and checked increasing generation. The chosen ID stays pinned
until a definitive disposition is reported for that ticket. Observation
changes between admissions belong to the caller and cannot replace a live pin.

While computing, a terminal compute abort releases either kind of work.
Successful inference compute releases the pin. Successful optimizer compute
keeps the pin while the caller settles its optimizer transaction. Only a
definitive optimizer commit or abort releases that pin. An unresolved reply
requires waiting for a definitive caller report. The controller does not
dispatch, settle, or advance a durable optimizer cursor.

Report validation checks ticket ownership and current generation first. An
absent, foreign, or retired ticket is invalid. A valid ticket with an event
outside its current phase returns a typed invalid-event error. Both errors
leave state unchanged. A successful terminal report retires its ticket and
does not change the preference or streak chosen at admission.
