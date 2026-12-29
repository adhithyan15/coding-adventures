## Unreleased - `-plan-file` reads are bounded and tool-file paths are resolved

- `-plan-file` was read with `os.ReadFile`: a plan linked to a device never
  ended. `plan.Read` now takes its reader, and the command injects
  `buildfile.Read`: regular files only, at most 64 MiB (the repository's plan
  is about 9.5 MB), refused by name. A refused plan is handled as an unreadable
  one already was (fall back to discovery; fatal for `-pr-shard-worker`).
- Containment was decided from the spelling of a path, so
  `/alias-of-repo/esc/p.json` with a committed `esc -> /outside` wrote into
  `/outside`. `boundaryOf` now resolves the path's directory and the root, and
  refuses a path that goes through the repository and ends up outside it. This
  covers the build plan, the build cache, the shard weights and the CI gate
  registry. A missing parent directory is still a "does not exist" error.
