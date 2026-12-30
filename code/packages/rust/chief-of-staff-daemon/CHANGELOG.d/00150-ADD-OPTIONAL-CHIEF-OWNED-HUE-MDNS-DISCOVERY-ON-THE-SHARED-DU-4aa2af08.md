- Add optional Chief-owned Hue mDNS discovery on the shared durable smart-home
  controller. Worker setup is idempotent, its lifecycle is explicitly
  start/stop/join managed with both listeners, and clock or actor failure stops
  the composed daemon.
