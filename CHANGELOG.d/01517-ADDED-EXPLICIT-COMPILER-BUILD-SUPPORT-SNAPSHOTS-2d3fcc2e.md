### Added: explicit compiler build-support snapshots

Add a separate closed20-file trusted support profile to the safe metadata
snapshot adapter, preserving the original metadata-only profile. External
pins, declared/actual budgets and immutable path-free catalogs remain
unqualified inputs. Explicitly account for compiler metadata dependencies
without exposing trusted build assets to candidate analysis. Four new control
groups preserve cross-profile isolation and refusal; no asset is host-loaded.
The live support snapshot retains actual164691272bytes. Driver build and
semantic effects remain independently required; F13 stays unavailable.
