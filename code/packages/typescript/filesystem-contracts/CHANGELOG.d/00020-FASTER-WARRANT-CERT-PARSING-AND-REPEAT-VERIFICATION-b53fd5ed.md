### Faster warrant.cert parsing and repeat verification

- Hash the original ASCII body bytes without rebuilding the certificate text or running the general UTF-8 encoder.
- Retain one immutable, digest-checked parse for identical text and recheck the current verification policy on every call.
