### Go CPU Scalar Affine Training

- Compile one graph-authored scalar affine model to inspectable training bytecode.
- Train both parameters on the Go CPU with finite binary64 checks and an atomic SGD update.
- Save and replay a strict data-only Go checkpoint with model identity and a fixed-order cursor.
- Check exact model identity and step parity against a public Python reference fixture.
