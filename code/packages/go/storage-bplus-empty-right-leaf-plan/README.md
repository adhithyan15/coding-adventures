# B+ empty right leaf plan

`storage-bplus-empty-right-leaf-plan` plans removal of an empty right leaf from its parent's separator list. It also points the preceding leaf at the removed leaf's successor. The result owns two ordered page images and identifies the retired page address; this package does not reuse or write that address.

The caller must supply the parent and adjacent leaf images from a previously admitted tree. Use `Remove(parentID, leftID, rightID, rightOrdinal, parentImage, leftImage, rightImage)` to obtain the left-leaf image followed by the parent image.

Run the Unix command list with `sh BUILD`; `BUILD_windows` contains the equivalent standalone commands.
