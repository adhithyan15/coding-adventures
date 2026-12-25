### Keep medical numerical qualification in explicit local environments

- Remove automatic NumPy/JAX/Optax/Chex acquisition from medical CI at the user's request; dependency policy and allowlists stay unchanged.
- Keep all four numerical/native-reader test commands as explicit local qualification, distinct from standard-library contracts and real native fixture replay.
- Verify 64 tests without site packages and the repository dependency inventory; preserve frozen model results and historical admission evidence.
