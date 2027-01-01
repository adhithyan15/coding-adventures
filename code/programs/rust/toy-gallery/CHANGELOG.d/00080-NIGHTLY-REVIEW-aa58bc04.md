## [Unreleased] - nightly review fixes (toy-gallery)

- The sweep treats fetched files as of unknown validity.
- The PNG size guard finds `IHDR` behind leading chunks.
- Oversized pictures inside archives fail the run.
- `fetch.sh` checks the host a redirect ended at.
- `apt-tools.lock` pins `libpng16-16t64` and `zlib1g`.
