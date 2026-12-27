# Hybrid publication of historical medical research evidence

Keep current implementation code, small fixtures and the original technical
report in Git. Publish only the four historical bulk evidence epochs as the
byte-preserving Hugging Face dataset archive. Do not remove the original branch
or alter inventories, weights, captured runtimes or original standalone download
ZIPs. Preserve compiled executables and original standalone ZIPs in the original
research workspace; their identity receipts, rather than those executable/ZIP
bytes, are present in this historical Git payload archive.

A small checked-in registry must bind the public dataset identity, immutable
40-hex commit, archive path/length/SHA256 and each epoch manifest's path, length,
SHA256, source revision and physical file count. The manifests remain inside the
archive; avoid copying thousands of generated rows back into Git. Record the
independent full-download verification receipt as data with no clinical claim.

Acquisition stays explicit and local. Standard CI does not download the archive,
execute captured binaries or install numerical tools. Readers must verify the
archive before inspecting its contents and distinguish physical records from
logical inventory entries whose runtime members are held in nested ZIPs.
Historical showcase HTML is captured evidence, not a newly deployed web page.

Publication is complete only after the hosted archive's bytes, every physical
manifest entry and all original logical inventories have independently passed
verification. A mutable main URL or an unverified hosting claim is insufficient.
