### Fixed — keep corpus verification within its build budget

Index parsed lessons by chapter before rendering a book. Compare the generated
and committed modality manifests while loading one track's lesson ASTs at a time.
Keep the real-corpus assertions together with their shared fixture so the rest
of the modality tests run independently.
Prepare the chapter snapshots once and keep the unreadable-inventory case
focused on the inventory inputs and one real lesson per track.
