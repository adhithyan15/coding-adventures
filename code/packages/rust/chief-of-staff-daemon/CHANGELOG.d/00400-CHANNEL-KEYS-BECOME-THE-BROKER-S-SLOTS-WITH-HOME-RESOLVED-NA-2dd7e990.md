- `channel_keys_become_the_broker_s_slots_with_home_resolved` names its
  unused broker `C:/unused` on Windows, where `/unused` is not absolute
  and the config refused it (`UnsafePath`). It failed the first time this
  crate's tests ran on windows-2025.
