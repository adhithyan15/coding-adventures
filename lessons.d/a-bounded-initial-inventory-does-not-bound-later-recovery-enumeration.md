# A bounded initial inventory does not bound later recovery enumeration

When adding a budget to an early directory scan, trace every downstream path
before describing the operation as bounded end to end. In locked LevelDB
creation, the new cap bounds only the pre-bootstrap freshness inventory;
`OpenRoot` later performs its existing shared recovery discovery snapshot,
which remains outside that cap. State the boundary where the budget applies
and identify later unbounded work explicitly in the API and docs.

This distinction prevents a local admission bound from being mistaken for a
whole-lifecycle resource guarantee. It does not require widening the slice to
change later recovery behavior.

category: Repo policy / workflow reminders
