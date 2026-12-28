- **The environment's closed set**: `GRANTABLE_ENVIRONMENT`, with S-I4a's
  deny-list as a redundant check. `apply` now returns
  `Result<&mut Command, ConfinementError>`, and refuses any other name with
  `ConfinementError::Environment`.
