### Enforce byte quotas before snapshotting and reseal verified inputs

- Snapshot within the validated file quota before consulting mutable filesystem state. Reseal live source digests and scope solver proofs to the bounded filesystem models.
