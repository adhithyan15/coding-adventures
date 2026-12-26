## Unreleased

### Security
- The `:visited` memo is keyed by link element, so a long `href` is hashed once
  per element instead of once per matching selector (CWE-400, #23718).
- Visited paint uses a fixed array, so painting a visited link allocates what
  painting an unvisited one does (CWE-200, #23718).
