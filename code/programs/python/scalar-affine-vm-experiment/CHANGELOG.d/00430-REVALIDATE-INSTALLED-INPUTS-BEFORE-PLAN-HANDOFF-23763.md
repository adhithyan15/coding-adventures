# Revalidate installed inputs before plan handoff

The installed controller now repeats its bounded selected-input identity read
after constructing the plan and before returning the plan/capture pair. A final
mismatch or read failure cleans the owned case once. Explicit context and source
identity providers support inert temporary-file controls; production behavior
keeps its existing defaults.
