---
category: Security boundaries
---

# An artifact packager must publish the same captured bytes that it verified

The full-corpus training kit initially checked a targeted shard hash, then read
that path again to write the ZIP. It also reread the manifest and did not bind
the copied catalog/profile to their manifest hashes. Review caught the gap
before execution. A file replacement between reads could leave a valid ZIP
inventory containing data other than the declared training inputs.

Read each bounded payload once, validate its captured length and digest against
the captured authority, and write those exact bytes. Recheck the authority at
completion. A ZIP CRC or a self-generated inventory verifies archive integrity;
it does not by itself bind the archive to the intended training corpus.
