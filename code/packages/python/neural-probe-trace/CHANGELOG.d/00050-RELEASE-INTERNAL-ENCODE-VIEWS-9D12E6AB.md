Release internal memoryviews created by `encode_into` on success and refusal,
so a retained `ValueError` traceback does not keep the caller's buffer exported.
No validation, wire, output, or caller-owned view behavior changes.
