## Preserve Metal tensor locations after local copies

- Read operands from their current tensor binding after transfer. Reject partial copies before modifying the destination.
