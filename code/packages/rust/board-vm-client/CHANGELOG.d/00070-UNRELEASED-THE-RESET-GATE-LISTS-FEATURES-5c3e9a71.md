### Fixed

- The bounded RESET gate admits the features it lists, with a reason each,
  instead of failing on any: `board-vm-runtime` declares `hot-path-in-ram` and
  `meter-in-memory`, both empty and off by default (#24276). An unlisted
  feature, `default`, or one that enables something still fails it.
