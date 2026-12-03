# single-layer-network (Kotlin)

Pure-Kotlin single-layer neural network supporting matrix forward prediction and
epoch-by-epoch gradient training over `LINEAR` and `SIGMOID` activations.

## Building & Testing

```bash
gradle --no-daemon --no-build-cache --max-workers=1 test check
```

Tests run via `kotlin/test-bootstrap` (`Suite`, `L0Runner`, TAP v14 output).
