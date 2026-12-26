- **`thread` is labelled `ambient`, not `unsupported`** (issue 22549, D18S
  S-P1a). The Linux base filter already let every agent create threads, so
  refusing only the manifest that declared a thread role confined nothing.
  `thread:spawn` and `thread:message` now lower to
  `<os>.base.ambient_threads` on every platform, Portable included: such a
  manifest launches, the rule restricts nothing, and the role name is not
  enforced. An agent without the capability is not single-threaded.

