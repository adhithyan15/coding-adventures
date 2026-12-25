## Unreleased — `PAYLOAD_SIZE_BACK_OFFSET` (#22958)

### Added

- `PAYLOAD_SIZE_BACK_OFFSET`: how far before a block's payload pointer its requested size is recorded. Compiled byte-buffer bounds checks load it. A test pins that the word is the exact requested size.

