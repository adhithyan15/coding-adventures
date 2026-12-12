# B+ tree leaf page

This package stores one ordered B+ tree leaf in a canonical fixed-width DBSP page. Slot zero carries the DBBL versioned header and next-leaf link. Remaining live slots contain canonical key/value records in strictly increasing unsigned byte order.

`Encode` and `Decode` return detached page and entry bytes. Both check the complete declaration and budget before encoding or returning a result. The package is pure Go and uses the admitted slotted-page and key/value-record codecs.

Run `sh BUILD` from this directory.
