# WAL witness prepare

`Prepare` reserves and plans a whole begin/image/commit/witness sequence.
Every prefix entry consumes physical capacity, while only legacy records are
projected into the existing transaction grammar. The accepted legacy plan is
then restored to physical LSNs and paired with a codec-validated witness.

The operation validates layouts and capacity before grammar, returns the
first lower refusal with a zero plan, performs no device effects, and returns
detached proposed page images.
