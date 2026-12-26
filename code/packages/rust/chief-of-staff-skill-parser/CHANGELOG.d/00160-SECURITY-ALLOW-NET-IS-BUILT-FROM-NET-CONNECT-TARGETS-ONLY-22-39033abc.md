- **Security:** `--allow-net` is built from `net:connect` targets only (#22757).
  A `net:dns` target used to add a port-less entry, which allows every port of
  that host, and a `net:listen` target became an outbound grant.
- **Breaking:** a `SKILL.md` that declares `net:listen` is refused with the new
  `SkillParseError::UnsupportedCapability`. Skills cannot listen yet.
