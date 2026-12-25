- Malformed markup declaration fallback now reconsumes the first non-matching
  byte in bogus-comment state, so `<!>` emits an empty comment and returns to
  data state.
