- Add locked-owner WAL rotation that durably prepares and attaches a successor
  before switching the active writer, preserving one pending old WAL for reads.

