---
category: Testing & coverage
---

# Prelaunch evidence snapshots need a namespace distinct from final collector output

Launch-time controller-source snapshots were initially copied into the same
`producers/` paths reserved by the final layout-repair collector. That collector
correctly refuses to overwrite any existing completion artifact, even if its
bytes happen to match. Review caught the collision while training was active,
before the collector had a chance to publish final artifacts.

Store preparatory snapshots under `preparatory-producers/` with explicit hashes
and keep the final collector namespace fresh. Preserve raw captured source
bytes, including EOF whitespace when its source hash is already bound; use an
exact-path whitespace attribute rather than rewriting a live captured helper.
Check destination inventories before starting an unattended collection DAG.
