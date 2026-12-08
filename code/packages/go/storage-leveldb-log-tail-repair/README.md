# storage-leveldb-log-tail-repair

This package applies the physical effects after another layer has admitted a
safe log end. `Repair` optionally truncates the caller-owned device to that end,
then performs exactly one `Sync`, even if no truncation was necessary. It does
not read, close, replace, or retry the device.

The caller must hold a stable exclusive file view and must publish its recovered
value only after `StageReady`. An error from `Truncate` prevents `Sync`; an error
from `Sync` leaves durability uncertain. Both errors are returned unchanged,
with a receipt that records the attempted boundary.
