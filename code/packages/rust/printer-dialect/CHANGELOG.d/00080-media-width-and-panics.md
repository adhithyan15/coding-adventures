### Fixed

- Toy: `expectations` filled `loaded_width_mm` from the chosen medium, so the
  gate claimed a media check nobody made. Dialects return `None`.
- Toy: a panic out of the job source, caught by the caller, left the encoder
  able to carry on with rows missing. It is now failed.
- Faults from `FaultyDialect` are tested in the middle of a job too.
