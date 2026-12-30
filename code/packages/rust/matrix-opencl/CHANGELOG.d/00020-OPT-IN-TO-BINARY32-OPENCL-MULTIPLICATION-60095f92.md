### Opt in to binary32 OpenCL multiplication

- Add [F32 Mul](../../../../specs/MX-opencl-f32-mul.md) through a typed device capability while preserving default Add-only attachment.
- Round binary32 products once, including subnormal inputs and outputs, using an integer OpenCL kernel.
- Exercise mixed Add/Mul graphs, completion faults, and transactional publication of staged buffers.
