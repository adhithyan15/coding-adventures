# ftl-erase-intent-set (Go)

This pure recovery layer binds caller-selected metadata observations to every
incomplete block in a terminal image. It validates shared geometry, image
shape, and block erase counts before indexing the supplied selections. Results
are bound in ascending target-block order even when selections arrive in a
different order.

Selections are caller-provided records and expected sequences. The package
does not search a record stream or restore a device. It delegates each
selected target to `ftl-protected-erase-intent`, returns its exact first
refusal, and returns no partial bindings if any target fails. Successful role
slices are detached from the input image and records.

Run `sh BUILD` with Go 1.26. All first-party dependencies are local modules.
