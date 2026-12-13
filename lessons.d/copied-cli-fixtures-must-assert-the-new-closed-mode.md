---
category: Testing & coverage
---

# Copied CLI fixtures must assert the new closed mode

The new five-view installed test correctly asked for module-installed but its
copied expected argument tuple still named use-installed. The closed-mode
assertion caught the stale fixture immediately. Update expected command
identities deliberately when adapting a test family, retaining the separate
older-mode regression tests instead of broadly rewriting their expectations.
Keep refusal cases for both the earlier view and the newly added one so
success in another view cannot mask the new snapshot's own policy failure.
