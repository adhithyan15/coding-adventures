## [Unreleased]

### Security

- The standalone CLI reports `base_trust: signoff-checked` when sign-off comparisons pass. This label does not claim detached-signature verification or signer authentication; `signed` is reserved for an authenticated gate path. Sign-off comparison and rejection behavior is unchanged.
