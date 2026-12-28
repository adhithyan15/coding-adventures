# Rust RESET metadata as a Go build-tool input

The Rust client RESET controller reads a committed-source metadata module, and its Python tests read a literal metadata fixture. Changes to those three files must select the existing Rust board-vm-client consumer and participate in both its fallback package cache key and the Kiln input export.

Exact new input paths:

- code/scripts/board_vm_client_reset_metadata.py
- code/scripts/tests/test_board_vm_client_reset_metadata.py
- code/scripts/tests/fixtures/board-vm-client-reset-metadata-v1.json

The full Rust client fallback and exported path list contains the existing five inputs plus those three paths in this order: response-exchange fixture, RESET controller, RESET controller tests, metadata helper, metadata test, metadata fixture, shared process supervisor, Rust Cargo config.

A change to any of the three metadata paths selects rust/board-vm-client in all and rust builds. It selects no other consumer in all, and selects no consumer for go, java, or typescript filters. Matching uses the exact raw Git path and does not stat the changed path, so a deletion still selects the consumer. Backup, nested, suffix, and backslash lookalikes select nothing.

The repository-input predicate and finite path list name the same three files. repositoryInputsForPackage("rust/board-vm-client") and repositoryInputsByPackage()["rust/board-vm-client"].paths expose the same exact eight-path list. The Kiln record remains finite: no globs and unknown == false.

The focused Go hash test changes each metadata path in a temporary fixture root and proves that the Rust client hash changes while an unrelated Rust protocol package hash does not. The selector test also proves that each path fails closed when the Rust client consumer is absent. These checks cover routing and cache inputs; they do not prove reachability or correctness of the Python controller's active code path. Separate Python source-sensitivity controls remain necessary.
## Synthetic cache fixture copies

The shared `copyFixedPointReaderInputs` fixture materializes the external inputs used by the fixed-point, game-clock, and game-input-frame cache tests. Its Rust client input list must include all eight paths in the same order as the fallback and exported input lists above. In particular, it must copy the metadata helper, metadata test, and metadata fixture along with the five pre-existing inputs. Otherwise the package hasher fails on a missing declared input before those cache tests can reach their cache-key assertions.
