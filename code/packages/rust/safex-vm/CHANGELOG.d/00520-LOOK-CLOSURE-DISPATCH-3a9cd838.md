# Look-window closure dispatch

Keeps the next look-window instruction in a local option while older
alternatives remain on the existing stack. Linear successors and the newest
accepted character successor avoid a redundant push/pop pair. Preserves the
original LIFO charge order, generation marks, look polarity, character/line
handling, reserved capacities and frozen workspace charges.

This warehouse experiment still requires final correctness qualification and
opposite-order native comparisons before release; it claims no measured
end-to-end gain yet.
