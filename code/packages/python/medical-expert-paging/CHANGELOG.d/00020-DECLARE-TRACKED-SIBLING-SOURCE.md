# Declare the tracked artifact transport sibling source

Add the exact uv source mapping for the existing artifact-transport dependency.
The unchanged dependency inventory now verifies its local tracked provenance
instead of classifying it as a new external distribution (#23951). Keep the
pinned version, both explicit BUILD installation edges, source, tests and
capability profile unchanged; no allowlist or gate change is introduced.
