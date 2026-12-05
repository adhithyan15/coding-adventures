# two-layer-network (Kotlin)

Pure-Kotlin two-layer neural network supporting matrix forward prediction and
backpropagation training over linear and sigmoid activations.

## Building & Testing

```bash
gradle --no-daemon --no-build-cache --max-workers=1 test check
```

Tests run via `kotlin/test-bootstrap` (`Suite`, `L0Runner`, TAP v14 output).
