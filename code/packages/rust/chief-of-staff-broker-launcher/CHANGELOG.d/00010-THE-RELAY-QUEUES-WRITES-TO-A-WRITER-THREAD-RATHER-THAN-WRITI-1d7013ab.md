- The relay queues writes to a writer thread rather than writing itself,
  so a broker that stops reading is caught by the deadline. It reports its
  end before any slow cleanup.
