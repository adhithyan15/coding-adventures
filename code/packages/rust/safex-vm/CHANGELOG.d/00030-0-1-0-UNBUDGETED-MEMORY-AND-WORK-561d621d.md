## 0.1.0: unbudgeted memory and work

- `find_all` result memory and the `split` piece list are charged to a new
  budget, `max_result_bytes`, before allocation, and reserved fallibly. Before
  this, a one-character match of a pattern with 256 captures could take
  hundreds of megabytes under default limits (CWE-770).
- `replace` charges template parts to the iteration budget, including parts
  that write nothing. Templates have a part limit, `max_template_parts`, and
  capture names are resolved once (CWE-400).
- The VM makes a capture-slot vector at the first `Save`, not at every start
  position.
- Lowering uses checked arithmetic and reports `SFX-INT-001` on overflow.
- The negative control counts only real disagreements and requires many, and
  a second control swaps in captures from another parse.
