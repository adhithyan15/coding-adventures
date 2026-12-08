# storage-leveldb-bootstrap-assess

This pure package classifies detached observations of the four initial
LevelDB bootstrap names against the canonical bootstrap plan. It performs no
filesystem I/O, retry, repair, or cleanup.

`Assess` requires one consistent directory listing containing `LOCK` and
matching `File` observations. It admits only ordered materialized prefixes:
manifest bytes may be an exact canonical prefix before later files appear;
the empty WAL may follow a complete manifest; staging CURRENT bytes may follow
the complete manifest and empty WAL; and published CURRENT must be complete.
Foreign names, inconsistent listings, nonregular files, arbitrary subsets,
extra bytes, and mismatches fail closed as `Unrecognized`.

Projection names describe observed bytes. Their sync-barrier implications are
conditional on execution by the canonical publisher and the stated crash
model; raw file bytes alone do not prove provenance or durability. In
particular, `CurrentPublished` still requires ordinary LevelDB open/recovery
before an application treats the database as valid. No classification
authorizes automatic retry or deletion.
