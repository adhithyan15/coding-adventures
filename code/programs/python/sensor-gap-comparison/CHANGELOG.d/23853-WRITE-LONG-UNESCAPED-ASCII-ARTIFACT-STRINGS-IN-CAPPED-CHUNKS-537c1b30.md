Write long unescaped ASCII artifact strings in capped chunks.

After validating the raw UTF-8 size, emit long unescaped ASCII keys and
values in chunks of at most 1024 bytes. The same aggregate cap applies to
each chunk, and canonical bytes and escape handling remain unchanged.
