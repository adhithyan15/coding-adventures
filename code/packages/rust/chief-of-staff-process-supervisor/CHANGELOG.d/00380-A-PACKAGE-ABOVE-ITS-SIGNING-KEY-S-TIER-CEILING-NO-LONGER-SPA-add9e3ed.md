- **A package above its signing key's tier ceiling no longer spawns** (D18V
  V-D2a; #22147). `spawn_verified` checked only the signature and digest, so a
  developer-signed manifest claiming Tier 3 got a host, model access and
  channels. It now refuses, before bindings, broker or host, with
  `PackageTierExceeded`, or `PackageManifest` for a manifest that does not
  parse or derive a host profile.
