- The append is an explicit state machine:
  - grant lookups and grant saves at most once each, before the
    reservation;
  - one reservation;
  - one commit attempt;
  - a refused commit can still be abandoned, once.
