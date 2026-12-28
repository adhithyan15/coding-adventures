---
category: Testing & coverage
---

# Container budgets must cover initial capacity, relocation and comparison work

An independent review of the extracted SafeX VM found that twice a logical
element's size did not cover the initial capacity of a fresh small vector.
It also did not cover simultaneous old and new buffers during relocating growth.
The derivation check now includes the initial floor and the same threefold
growth headroom used by the rest of the ambiguity checker. A regression compares
charged bytes against actual retained capacity and the possible old-plus-new
capacity at each growth.

At closure merges, equality of obligation and capture-slot vectors also ran
before enough work was charged. The replacement loop charges comparisons before
reading elements and stops at a duplicate or the two-arrival cap.

When a quota promises to bound memory or work, account for container capacity,
transient allocations and data-dependent comparisons, not only logical item
counts. Keep allocator metadata exclusions explicit, and measure or test the
assumptions independently of the formula.
