- Add locked `DB.Flush` to merge the pending and recovered WAL runs into a
  bounded SST, append its checked MANIFEST edit, and install the held table
  only after durable acknowledgement. After installation, attempt retirement
  of captured WAL names made unselected by that edit; report retirement
  failures separately from successful data installation. Add caller-held
  opaque tickets for same-owner retry after uncertain WAL retirement.

