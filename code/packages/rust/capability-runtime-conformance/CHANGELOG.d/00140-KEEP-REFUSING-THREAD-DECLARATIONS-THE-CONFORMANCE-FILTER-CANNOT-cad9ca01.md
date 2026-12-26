- Keep refusing `thread:*` declarations unless `allow_coarse_thread` is set
  (issue 22549). The gate used to refuse them only because the capability
  plan labelled threads `Unsupported`; the plan now labels them `Ambient`,
  matching the base filters that let every agent create threads. The gate's
  own filter still denies `clone`, so it now refuses those declarations
  itself, and its behaviour is unchanged.

