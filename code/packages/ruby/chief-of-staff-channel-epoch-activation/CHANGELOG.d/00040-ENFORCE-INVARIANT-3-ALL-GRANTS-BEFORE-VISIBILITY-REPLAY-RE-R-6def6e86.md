- Enforce invariant 3, "all grants before visibility": replay re-reads every
  grant from public storage and byte-compares before activation may advance the
  epoch, rather than trusting the record the backend echoed from its own write.
