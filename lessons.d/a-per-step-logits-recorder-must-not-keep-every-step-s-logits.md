---
category: Python
---

# A per-step logits recorder must not keep every step's logits: on a long LLM run it exhausts the container

### What happened

ADJ107 phase 3 recorded per-token log-probs from a local Qwen3-8B (llama-cpp-python) with
a logits processor. The processor appended a float64 copy of every step's logits (about
1.2 MB each) and resolved the chosen tokens after generation. Across rows the process grew
by roughly 40 MB per row on top of a 10 GB baseline. The cloud container has 16 GB and no
swap, so it was killed, and restarted, every 20-60 rows. That took down every other
background job too. The symptom was "the container keeps restarting", not an error.

### The fix

Keep O(1) logits. Hold only the latest step's array. The next processor call receives
`input_ids` ending in the token that step chose, so record that one value and drop the
array. The final step's array is read once generation ends. On three already-completed
rows, the new recorder produced byte-identical log-probs, and RSS stayed flat (about 1 MB
per row).

### Do differently

* Before a long local-model run, watch the process's `VmRSS` in `/proc/<pid>/status`
  for a few rows. Use the model process, not a wrapper. "Available memory" understates
  growth, because mmapped weights count as cache.
* Never retain per-step vocabulary-sized arrays. Reduce each step to the numbers you
  need inside the callback.
* If a container restarts repeatedly while a big model runs, suspect memory first.

