# F3 provenance and capability boundary

Private F3 source epoch d773ce317722b72d7541e5a30c32a96f38ab9b2c2c2df540048bfa4e4e76d8d6,
qualification 4d8f6c31cf14ad7d7e0bf04fcfe5413f6d148db02c43b2e81d17e0630a05c089,
and one_shot.py aedfee98711fefbcd34b74260a796b5521a9c492d8a922f0d67c798ad2373d7d
remain frozen. This separately versioned core extracts immutable/one-shot semantics
and adds byte receipts and provider-neutral staging. It does not replace them.

Concrete F3 POSIX code uses filesystem list/read/create/write/delete, flock,
fsync, atomic hard-link publication and a native journal dependency. That is a
NONEMPTY native/transitive capability profile requiring signed approval. Current
Python generation does not emit this conditional transaction interface. No policy
exception, empty native profile or native adapter is released here. Selected
applications retain runtime/distribution admission, resource scope, conditional
atomicity, handle lifetime and platform-refusal obligations.

F3 has separate actual interruption/no-overwrite and process/FIFO controls,
eight interaction tests, browser/cold paging/routing and TRAIN-only numerical
method qualification. Those are private concrete-adapter evidence, not this
package's cloud durability or model-quality claims. The public core contains no
host calls. Injected stores have real effects; its empty CORE manifest cannot
authorize them. Protocols are a manual bridge; independent static/native/runtime
validation remains required. #23828 tracks full integration; #23929 tracks the signed native adapter/generation gap.

Independent public-slice review #23932 found a suppressing-context completion gap
that was not attributed to a model. The separate core now requires an explicit
validated-commit witness after context exit, with owned suppression controls.
Frozen F3 and the active qualified training application are unchanged.
