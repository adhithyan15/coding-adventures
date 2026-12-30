### Fixed — keep canonical document parents in their checkout

Reject canonical document parents on another filesystem root before
reading or writing shards. Cover drive and network-share path results
alongside ordinary parent traversal.
