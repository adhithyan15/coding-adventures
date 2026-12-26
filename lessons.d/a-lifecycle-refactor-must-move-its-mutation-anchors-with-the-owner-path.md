# A lifecycle refactor must move its mutation anchors with the owner path

When ownership or cleanup logic moves from a public wrapper into a shared
helper, update mutation controls to target the new helper in the same change.
A stale source anchor can make the runner stop before it tests the behavior,
which leaves a refactor looking less verified than it is and hides the useful
negative control. Keep the mutation's behavioral witness pointed at the
publicly observed contract, even when the mutation edits a private helper.
