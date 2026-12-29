## Unreleased - the build cache and plan are written without following links

- `cache.Save` and `plan.Write` wrote `<path>.tmp` with `os.WriteFile`, which
  follows links: a committed `.build-cache.json.tmp` or `build-plan.json.tmp`
  symlink was written through, possibly outside the checkout. Both now use
  `buildfile.Write` (random `O_EXCL` temporary file under `os.Root`, then
  rename), injected by the command.
- A destination that is a link or not a regular file is refused by name and
  left alone: a warning for the cache, an error for the plan.
- An existing file keeps its mode. A new cache is created 0600, a new plan 0644.
