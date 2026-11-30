---
category: Testing & coverage
---

# Removing a shared field requires checking every constructor

# Removing a shared field requires checking every constructor

While moving manifest presence onto each language-role projection, I removed
the common `found` field but left one closure-snapshot struct literal assigning
it. The focused Go test failed at compile time. Search all struct literals and
constructors when relocating a field, then compile the affected package before
continuing the behavioral tests.
