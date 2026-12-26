- **Shard-aware `ConnectionId` allocation.** Each reactor now stamps its shard
  index into the low `shard_bits` of every `ConnectionId` it allocates
  (`id = (sequence << shard_bits) | shard_index`), so a multi-reactor mailbox can
  route a write to the one reactor that owns a connection with pure arithmetic and
  no shared registry. A lone reactor uses `shard_bits == 0`, leaving ids
  byte-identical to the previous sequence-counter scheme.
