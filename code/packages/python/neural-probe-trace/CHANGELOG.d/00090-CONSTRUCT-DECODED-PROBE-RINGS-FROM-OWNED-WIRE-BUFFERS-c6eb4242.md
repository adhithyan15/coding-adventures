Construct decoded probe rings from owned wire buffers

Copy the admitted wire image into its owned bytearray and adopt that storage with the validated cursors. Fresh rings and reset still write canonical headers; decode preserves the header already in the copy.
