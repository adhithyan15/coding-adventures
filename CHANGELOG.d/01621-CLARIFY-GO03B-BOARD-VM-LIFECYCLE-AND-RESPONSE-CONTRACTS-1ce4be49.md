### Clarify Go03b board VM lifecycle and response contracts

Proposed specification-only clarifications for Go03b make CAPS limits explicit before upload, define the bounded upload sequence, and define RUN and STOP admission, ordering, and cleanup transitions. The amendment also clarifies existing upload-response echoes, request and response ID correlation, and failure precedence without introducing new wire fields or encoding.

This changelog shard records a specification proposal only. It does not implement an SDK, claim full-runtime qualification, or change the production protocol.
