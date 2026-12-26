- Before encrypting, the broker checks every reserved header, and refuses
  to encrypt twice under one sequence (nonce reuse) within its lifetime.
