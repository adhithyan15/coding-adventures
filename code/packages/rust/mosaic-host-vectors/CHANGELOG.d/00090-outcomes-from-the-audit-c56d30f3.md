## Security: a pass needs the audit record (review L1)

- Breaking for drivers: `perform` is given `Step::blinded()`, and an agent's `Observation::outcomes` (from the host's audit sink) must match. Refusal vectors state `expect.snapshot`.
