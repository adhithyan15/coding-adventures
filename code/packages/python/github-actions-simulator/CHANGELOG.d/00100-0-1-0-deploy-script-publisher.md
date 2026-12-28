### Changed

- The publisher is now `code/scripts/deploy_gh_pages.py` and the scaffold
  generator's inline git, not `peaceiris/actions-gh-pages`, which the
  repository forbids. `GhPagesRemote` models commits and fast-forward pushes,
  and `publisher.publish` models the clone, commit, push and retry loop with
  injected waits.
- Faults: clone failure, forbidden push, network loss before and after a push,
  a concurrent writer of the same or another directory, and a failed fetch.
  Main's tip is injected (`MainBranch`), so a stale re-run check can be acted
  out.
- I5 now asks that a re-run publish only after proving main's tip, and never
  end green with the site unpublished. I10 (no lost update) is new.

### Added

- `sat.RERUN` (`I5r`) and `publish_sat`, which proves five properties of the
  retry loop.
