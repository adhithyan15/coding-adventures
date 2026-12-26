- Add `ServiceRegistry::list_entries`, a per-record listing that reports an
  undecodable record as `RegistryListEntry::Corrupt` (host name when the key is
  valid, plus a bounded diagnostic of at most `MAX_DIAGNOSTIC_BYTES`) instead of
  failing the whole listing. Strict `list` is unchanged. See D18R R2a (#12137).
