### Retry transient network failures in the Unicode 17 source download

- `code/scripts/generate_tracked_artifact_unicode17.py` now retries the pinned `www.unicode.org` download up to four times (2 s, 4 s and 8 s back-off) on transient failures only: socket and TLS timeouts, refused or reset connections, and HTTP 429 and 5xx. A CI conformance job had failed on "The handshake operation timed out", which was infrastructure noise.
- The script never retries a refused redirect, an HTTP 4xx other than 429, a final-URL drift, or a size or SHA-256 mismatch. Integrity stays fail-closed: a retry can only return bytes that must still match the pinned size and digest.
- Added six download tests: a transient timeout recovers, the attempt count is bounded, a 503 is retried while a 404 is not, and an integrity failure, a refused redirect and URL drift each get exactly one attempt.
