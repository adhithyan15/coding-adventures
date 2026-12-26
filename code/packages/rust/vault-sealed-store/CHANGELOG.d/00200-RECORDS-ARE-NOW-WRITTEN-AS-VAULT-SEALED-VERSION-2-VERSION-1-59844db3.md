- Records are now written as `vault_sealed_version: 2`. Version 1 records
  still read until their namespace is first written, which migrates them.
  `delete` now requires the KEK as well, which `unseal` already provides,
  because it writes the sealed index. It also checks `if_revision` before
  writing a tombstone, so a delete that is going to fail cannot hide the
  record.

