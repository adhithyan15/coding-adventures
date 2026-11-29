# Go storage page retirement image

`Prepare` resolves a managed page through the admitted placement map, applies
one lifecycle retirement at the supplied generation and commit boundary, and
encodes a detached full-page ownership-cell image. The WAL target is the mapped
cell ID; the frame retains the original managed page ID. Placement and
lifecycle refusals preserve their exact lower error identities and return a
zero plan. This pure operation does not access storage.

The caller must keep the observations used to prepare the plan stable until a
later transaction-admission step qualifies them against the current device.

Run the commands in `BUILD` or `BUILD_windows`. The deterministic bounded model
checks lifecycle phases and boundary precedence. Run
`go test -run '^$' -fuzz '^FuzzPrepareRetirementImage$' -fuzztime=100000x -parallel 1`
for coverage-guided lifecycle inputs.
