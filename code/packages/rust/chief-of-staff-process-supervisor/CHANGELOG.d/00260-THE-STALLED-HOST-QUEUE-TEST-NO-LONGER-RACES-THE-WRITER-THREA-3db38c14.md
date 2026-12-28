- The stalled-host queue test no longer races the writer thread. It used
  to assert a refusal right after the queue first filled, but the thread
  could take its first frame in between, which freed a slot (seen on macOS
  CI). It now refills until exactly `MAX_QUEUED_FRAMES + 1` frames are
  accepted, which can only happen once the thread is stuck on its first.
