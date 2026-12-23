- The check reads KEY NAMES, never values, so an identity carried as a value
  still passes: `{"spec": {"args": ["--to", "peer-7"]}}`, an identity used as a
  map key under an innocuous parent, or one base64-encoded inside a string.
  That is inherent -- an `Any` position is uninterpreted by definition, and
  only the handler knows which string is an id. Real closure needs the identity
  to come from supervisor-side wiring rather than from a blob the agent
  authors.
