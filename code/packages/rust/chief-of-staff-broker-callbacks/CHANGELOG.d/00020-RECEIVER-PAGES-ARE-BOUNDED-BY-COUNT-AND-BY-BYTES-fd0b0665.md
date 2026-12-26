- Receiver pages are bounded by count and by bytes:
  - their messages fit under the data-plane response cap, so they always
    decrypt into a response the host can take;
  - messages plus the grants they carry fit within 960 KiB.

  A page carries the receiver's grants for every epoch in it.
