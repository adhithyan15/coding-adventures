## [Unreleased] — Borrow settled local buffer ranges

Borrow checked read-only or writable views directly from owned local allocations.
Reuse the same admission checks for the existing copy methods and tie the views
to pool borrows so release and slot reuse wait for the view to end.
