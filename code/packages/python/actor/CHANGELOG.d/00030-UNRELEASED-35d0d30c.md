## [Unreleased] — fair sequential scheduling

### Fixed
- Make both public run methods give each ready actor one message per insertion-order pass, so self-sending actors yield to ready peers while actor-local FIFO, creation, stop handling, dead letters, and statistics remain intact.
