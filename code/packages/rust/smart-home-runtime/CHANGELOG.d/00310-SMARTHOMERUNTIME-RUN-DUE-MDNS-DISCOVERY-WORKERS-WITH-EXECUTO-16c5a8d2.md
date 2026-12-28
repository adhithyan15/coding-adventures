- `SmartHomeRuntime::run_due_mdns_discovery_workers_with_executor` and
  `MdnsDiscoveryRunAdapter` for supervised mDNS discovery passes that execute
  due scan plans through injectable runners, record scheduled run summaries,
  and convert adapter failures into deterministic failed worker runs.
