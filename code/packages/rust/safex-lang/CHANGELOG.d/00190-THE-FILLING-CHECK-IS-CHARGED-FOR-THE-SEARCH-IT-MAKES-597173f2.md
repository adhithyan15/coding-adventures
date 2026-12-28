## The filling check is charged for the search it makes

- The check that a run fills its item now searches the run's ranges by halves,
  and is charged for that. It was charged for a look at every range, so three
  copies of a DNS-like label over `letter` joined by a mark exceeded the
  default budget (`SFX-LIM-007`) and now compile.
