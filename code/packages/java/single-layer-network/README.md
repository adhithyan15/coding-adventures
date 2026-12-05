# single-layer-network (Java)

Pure-Java single-layer neural network supporting matrix forward prediction and
epoch-by-epoch gradient training over linear and non-linear activations.

## Building & Testing

```bash
gradle --no-daemon --no-build-cache --max-workers=1 test check
```

Tests run via `java/test-bootstrap` (`Suite`, `L0Runner`, TAP v14 output).
