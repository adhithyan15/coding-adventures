## Lower bounded depthwise convolution

- Build valid F32 depthwise NHWC convolution from existing MatrixIR operations.
- Share the height slice across each row of taps and keep their accumulation ordered.
- Check caller caps for operations, logical tensor bytes and product work before construction.
