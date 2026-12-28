- Fix an unhandled `EPIPE` 'error' event (a macOS CI flake that failed the
  whole Vitest run during "fails closed when a capability stream pump ignores
  bounded cancellation"). When the plugin process exits while a frame is in
  flight, Node reports the broken pipe both to the write callback and as an
  'error' event on the child's stdin, and nothing listened for the event.
  `RpcPeer` now always listens on its input stream and treats an error there
  as a failed transport (`fail()`: every pending request rejects), matching
  how the read loop handles a broken output. Added a regression test that
  emits EPIPE on an input with no other listener (it fails without the fix).

