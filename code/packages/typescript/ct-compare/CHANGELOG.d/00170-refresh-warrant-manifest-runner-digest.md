# Refresh the Warrant manifest runner digest

Regenerate the CT compare Warrant manifest and domain-label sidecar with the
pinned Warrant corpus producer. Shared runner source additions changed the
source digest embedded in the manifest. The producer now emits the current
runner digest, and the regenerated manifest and labels pass the corresponding
checks. No CT compare implementation code changed.
