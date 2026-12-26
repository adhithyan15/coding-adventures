- A `TableMachine` whose `handle` a shell calls itself now withdraws what a torn
  call queued (owed as `Abandoned`) before handling again, instead of queueing
  it a second time.
