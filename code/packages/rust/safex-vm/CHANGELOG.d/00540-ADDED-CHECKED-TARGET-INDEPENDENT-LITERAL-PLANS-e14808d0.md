### Added - checked target-independent literal plans

Added private K1 literal-plan preparation from the actual validated VM program,
with separate injected metadata and storage providers. The engine checks
instruction/retained-capacity limits, exact proposal fields and empty bounded
buffers before filling owned literal data. Providers receive no raw payloads
and are not retained or called while matching. Typed refusals preserve the
previous plan and selection.

Tests cover equivalent lowered forms, every ASCII payload byte, unsupported
shapes, boundary limits, malformed proposals, refused/invalid storage and
unchanged matching/usage. Plans contain no CPU width or GPU operation and add
no accelerated execution, new dependency, host capability or speed claim.
