# DB12d6a — Audit two histories that leave the same WAL tail

The current WAL scanner recognizes vacancy, a complete prefix and
a damaged tail. Reopen refuses a damaged tail before writing data.
Identify the observation a future recovery policy needs to permit
truncation safely.
[WAL slot](DB12b1-go-wal-page-slot.md) · [Reopen](DB12d5-go-wal-reopen.md) · [HDD split cuts](DB06b2d4-go-bplus-sparse-hdd-integration.md)

Use the 512-sector HDD split fixture and its own Ready checkpoint.
Build two histories through the existing block and WAL stack.

1. Interrupt the final commit record during its physical media
   writes, leaving a checksum-damaged tail. Read the raw durable
   log, checkpoints and data through a restarted device.
2. Complete that commit record's media barrier. Interrupt the
   transaction before its first data write, preserving the old
   data image. In a detached copy of the recovered media image,
   model a corruption of the acknowledged commit slot that
   produces the exact bytes from the first history.

Confirm that the second history contains an acknowledged log
barrier before the modeled corruption. Compare the complete
raw images, including the preceding log slots, both checkpoints,
the old data pages and untouched neighbors. Reopen both images
and verify the same typed damaged slot and no write or flush
attempt. This audit uses a detached corruption model and exercises the
existing recovery behavior.

Record when the two histories differ in acknowledgement and why
current persisted bytes lose that distinction. A later item will
specify the publication evidence available to restart and the
fault domain that evidence covers. Prove preservation of all
acknowledged ranks before relaxing the tail refusal.

## Independent witness

A cut at the third byte of sector two in the sixth WAL barrier produced
physical slot 12 with a damaged checksum. The other history acknowledged
that barrier and stopped before the first data write. Its clean durable
image reopened the complete split. Replacing only slot 12 in a detached
copy with the modeled corruption made all 512 sectors byte-identical to
the interrupted append. Both reopens returned the same damaged slot
with zero writes and flushes. The integration test in `07b7e06eda8`
retains both histories. It passed both command lists, race, vet, tidy
and emulated Linux/386.
