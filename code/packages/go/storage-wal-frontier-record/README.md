# WAL frontier record

This package encodes and decodes the fixed 48-byte DBRF frame for a durable
WAL frontier. The record contains an epoch, generation, and last committed
physical WAL rank. Epoch and generation use the portable integer ceiling;
generation one names the baseline rank zero, while later generations require
rank two or greater.

The payload starts with `DBWF`, version one, a zero final-publication guard,
and two zero reserved bytes. The existing record-frame package owns the DBRF
header and CRC-32C. Decode returns only scalar fields and never retains caller
bytes. Encode returns an independently owned frame.

This package only validates the record representation. Mirror selection,
physical publication, and recovery belong to higher layers.
