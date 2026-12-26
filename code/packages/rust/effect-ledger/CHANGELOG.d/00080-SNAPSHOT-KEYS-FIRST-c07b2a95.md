- Snapshots write the message and event keys before entries and history, so a
  salvage that keeps only part of a snapshot neither refuses to open nor shows
  a finished message that could be begun again. A key without its entry is
  answered as in doubt.
