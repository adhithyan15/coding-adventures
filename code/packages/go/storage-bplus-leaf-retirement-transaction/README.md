# B+ leaf retirement transaction

`Retire` captures a validated empty-right-leaf plan and sends its left-leaf
and parent images to one checkpoint-Ready WAL transaction. It returns the
lower commit receipt unchanged, including a durable log receipt when replay
fails. The retired page is reported only after successful acknowledgement;
its old bytes remain intact until a separate reclamation contract permits
reuse. The caller keeps the device interval serialized across capture and
publication.

Run `sh BUILD` from this directory.
