Reuse one buffer for development-prefix identity frames.

Pack each verified row into a fixed 150-byte buffer and hash only its
written bytes. Preserve the v1 digest, signed zero and refusal order.
