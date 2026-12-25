- New `consume_for(vault_ref, agent, destination)` (VLT06 P8, P9). The runtime
  now records the attested agent with every lease. `consume_for` refuses,
  without consuming, unless the agent matches and the destination is
  provisioned. That makes a leaked bearer reference useless, and keeps a key
  minted for one API off every other host the agent may reach. The secrets
  lock is held through consumption, so a concurrent rotation cannot land
  between the decision and the redemption. `consume` remains for trusted
  handlers that are not network operations.
