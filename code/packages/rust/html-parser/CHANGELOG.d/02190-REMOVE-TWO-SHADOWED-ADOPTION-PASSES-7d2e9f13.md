### Removed

- Two formatting-end-tag passes (nested special blocks, list container) that
  were never reached by the suite or by 480,000 random inputs. The two
  `across_block` passes, which run first, take these shapes. The existing
  tests for both shapes are unchanged and pass.
