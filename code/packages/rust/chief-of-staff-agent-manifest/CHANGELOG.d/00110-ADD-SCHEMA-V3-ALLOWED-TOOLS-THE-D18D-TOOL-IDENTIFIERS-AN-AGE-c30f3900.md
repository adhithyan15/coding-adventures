- Add schema-v3 `allowed_tools`: the D18D tool identifiers an agent may call.
  Before v3 the signed manifest named no tools at all, so `HostProfile
  .allowed_tools` had no signed source and a profile-backed supervisor could not
  be derived from the manifest.
