- EOF after a malformed markup declaration opener such as `<!` now emits an
  empty bogus comment with `incorrectly-opened-comment` instead of preserving
  the opener as text.
