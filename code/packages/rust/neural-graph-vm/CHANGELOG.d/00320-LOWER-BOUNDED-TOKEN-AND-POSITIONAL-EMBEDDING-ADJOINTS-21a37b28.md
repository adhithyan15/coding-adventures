## Lower bounded token and positional embedding adjoints

- Bind one-hot tokens and upstream features with an explicit bounded F32 shape.
- Sum contributions for repeated token IDs and return direct positional rows.
- Check input bounds and both readbacks before returning their gradients.
