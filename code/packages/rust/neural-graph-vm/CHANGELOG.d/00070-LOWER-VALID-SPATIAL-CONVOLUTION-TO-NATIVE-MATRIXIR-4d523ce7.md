## Lower valid spatial convolution to native MatrixIR

- Pack frozen 2-D kernels for a bounded F32 MatMul with NHWC input and output.
- Check stride, channel, shape, payload, storage, and work limits.
- Verify asymmetric taps, independent stride axes, and native extent boundaries.
