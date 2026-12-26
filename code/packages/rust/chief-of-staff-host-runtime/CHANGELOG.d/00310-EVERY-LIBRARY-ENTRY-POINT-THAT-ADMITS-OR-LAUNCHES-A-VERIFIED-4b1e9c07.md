- **Every library entry point that admits or launches a verified package now
  applies `check_package_manifest` first** (D18V V-D2a; issue 22530):
  `spawn_verified`, `spawn_deno_verified`, `spawn_deno_from_package`,
  `HostProcessSpec::deny_all_deno` and `run_deno_agent_verified`. Before, they
  compared only the operator profile's `max_tier` with the signing key's
  ceiling, so a package whose manifest claimed more than its key allows was
  admitted through them.
