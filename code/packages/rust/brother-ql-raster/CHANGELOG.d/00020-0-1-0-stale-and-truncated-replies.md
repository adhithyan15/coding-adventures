### Changed

- `Ql800` declares `completion_needs_busy`, so a "completed" left over from an
  earlier job is not believed.
- `frame_status` drops a reply cut short by the next one's header instead of
  letting it swallow that reply.
