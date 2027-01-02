# NN38i — Complete read-only V1 paged state

A portable checkpoint exporter can read one committed [NN38a] page through
`PagedState::with_state(page, use_state)`. The callback borrows two immutable
binary64 slices in weight and optimizer order. The view validates the same
complete page that an update uses. The caller chooses which pages to export
and owns its output and other callback effects.

An uncertain handle requires reopen before any backing call. An invalid page
index also refuses before page I/O. For a valid page, read exactly one record
at the index and revision chosen by the current manifest. Request the whole
extent from the injected backing. Check the address, extent, weights and
full-page integrity, and finiteness of both vectors before invoking the
callback. Binary64 words retain their signed zeros and subnormals. A backing
or validation failure leaves the callback untouched.

The view does not stage a page, publish a manifest, advance the cursor,
change the last request, read a different bank, or scan other pages.
It adds no authority or wire records. The existing `with_weights` still
requests only the weights prefix. The exclusive session and backing
contract are the same as in NN38a.

The working payload contains one encoded page and two decoded vectors,
at most 2,097,176 bytes at the maximum width, plus fixed-size codec work.
The encoded page can be released before the callback. Allocator overhead,
backing storage and caller-owned export state have separate costs.

[NN38a]: NN38a-rust-paged-state.md
