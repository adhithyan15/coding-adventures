Validate immutable probe-ring slots before allocating retained storage

Check canonical slots in exact bytes before constructing the owned ring.
Validate other buffers after copying into owned storage.
