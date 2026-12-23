### ADJ-PACKAGES: importable rulebook packages (design)

- Add the approved, not yet implemented design for ADJ rulebook packages: manifest, content hash, lockfile, resolution through an injected capability, `::` qualified names, and a staged move of the stdlib and `mycin-2026` libraries.
- Record that the build tool discovers nested `code/packages/adj/<ns>/<name>/` directories but cannot yet hash them, so a build-tool change precedes any package.
- Spec only. No code and no new per-PR check.
