---
category: Rust
---

# BlueZ UUID rows remain service metadata while UART UUIDs also identify characteristics

`bluetooth_device_from_bluezctl_info` records every parsed `UUID:` row in
`service_uuids`. The Board VM write and notify UUIDs are additionally added to
`characteristic_uuids`; they do not replace their service-list entries. A new
parser fixture initially expected only the primary service UUID and failed.

When asserting discovered metadata, follow the parser's actual public contract:
check all UUID rows in the service list, and check only the recognized UART
characteristics in the characteristic list. Exercise endpoint-candidate
selection separately so service and characteristic matching remain distinct.
