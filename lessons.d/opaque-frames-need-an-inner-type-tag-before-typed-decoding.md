---
category: Security boundaries
---

# Opaque frames need an inner type tag before typed decoding

DBRF intentionally frames opaque payloads, so its outer magic and checksum do not identify a payload schema. A typed decoder that checks only version, length, or reserved fields can accidentally accept a different DBRF consumer’s payload when the layouts overlap. Add a distinct inner domain tag and validate it before interpreting fields. Keep the tag separate from integrity: a tag prevents protocol confusion, while CRC detects accidental corruption and proves neither provenance nor authenticity.
