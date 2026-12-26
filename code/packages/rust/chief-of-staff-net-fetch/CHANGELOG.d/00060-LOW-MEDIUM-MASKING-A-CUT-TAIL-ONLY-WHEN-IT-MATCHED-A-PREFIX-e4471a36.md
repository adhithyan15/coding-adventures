- **LOW-MEDIUM**: masking a cut tail only when it matched a prefix of the
  secret leaked the secret a byte at a time. The tail is now dropped
  unconditionally.
