# NN38h — Paired Rust page admission

The optional `update_pair_with_admission` entry point for [NN38g] calls
an injected external scheduler at two boundaries. `update_pair` retains
its existing behavior and accepts both phases internally.

1. Validate the handle and request first. An uncertain handle, an exact
   duplicate or an invalid sequence completes without any admission,
   selection, update callback or page I/O.
2. Request the router phase before allocating or reading its page buffers.
   On admission, read and verify the previous router and call the selector.
3. Validate the selector's chosen expert index and request that expert's
   phase. Until admission succeeds, only the previous router has been
   read. The router update callback, router stage and all expert activity
   occur after the expert admission succeeds.
4. Update and stage the router, release its buffers, then read, update
   and stage the selected expert. Publish the pair as in NN38g.

A demand identifies `Router` (logical page zero) or `SelectedExpert`
(the positive logical expert page). It includes the exact encoded byte
count passed to `Backing::read_page` and the exact encoded byte count
passed to `Backing::stage_page` for that phase. Both equal the full
page extent, including its header. The phase's explicit page buffer
count adds the encoded buffer and the two decoded binary64 vectors
using checked arithmetic. At widths 12 and 13, these demands are
216/216/408 bytes for the router and 232/232/440 bytes for the expert.

The callback evaluates each phase separately. The router buffers are
live while the callback evaluates the prospective selected demand and
are released before allocating the expert's buffers. The two demands
therefore describe sequential phase payloads. Manifest storage and
publication, backing buffers, allocator overhead, and scheduler and
update callback allocations are outside this interface. The caller
owns any external reservation and release effects of its callback.

A scheduler refusal propagates as the existing `Error::Callback` with
its supplied reason. Either refusal leaves the previous manifest and
all banks unchanged. The same request can be retried and is validated
and admitted again against the previous committed router. A successful
admission follows the existing NN38g update and recovery rules. The
manifest, page encoding and `Backing` contract are shared with NN38g.

[NN38g]: NN38g-rust-paired-paged-state.md
