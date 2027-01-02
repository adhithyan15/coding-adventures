## [Unreleased] — Read complete paged state for export

Verify one complete committed page and lend its weights and optimizer
vectors to a read-only callback. Preserve the current cursor, bank
contents and weights-only read path.
