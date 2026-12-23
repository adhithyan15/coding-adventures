- The production-composition test writes the developer public key its
  config names. Composing a model-tool surface now loads the keyring, because
  the daemon's agent tool source verifies each host's package before offering
  `net.fetch` or `vault.request_lease`.
