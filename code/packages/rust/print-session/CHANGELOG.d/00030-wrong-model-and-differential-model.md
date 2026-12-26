### Fixed

- A printer of another model was printed on. A reply naming another model now
  ends preflight with `WrongModel`, before any job byte (PRN05 preflight step
  4); during a job it ends the job.

### Added

- Tests on a second printer language (`ToyDialect`): device faults (cover open,
  media out, cable pulled, no reply, garbage) with no automatic reprint, and a
  differential test against a reference model.
- SIM-6 now compares the decoded pages with the input, and SIM-7 requires
  `Printed` on a fault-free run, as PRN05 says.
