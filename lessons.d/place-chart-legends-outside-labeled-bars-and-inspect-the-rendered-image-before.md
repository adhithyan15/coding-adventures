---
category: Testing & coverage
---

# Place chart legends outside labeled bars and inspect the rendered image before publication

The first layout-repair result figure placed its legend over the 89.7% bar label. Moving the axes legend below the plot then collided with the limitations footnote. Both versions passed their numerical hash checks.

Inspect the actual PNG before publishing. Reserve a figure-level legend band between tick labels and the footnote, then inspect again. Preserve executed producer versions and regenerated artifact identities rather than silently replacing their source. The final figure changed presentation only; source metrics and CSV bytes stayed identical.
