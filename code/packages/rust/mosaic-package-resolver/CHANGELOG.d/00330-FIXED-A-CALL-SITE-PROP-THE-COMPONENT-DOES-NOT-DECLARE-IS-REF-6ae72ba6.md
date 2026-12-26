### Fixed — a call-site prop the component does not declare is refused (#23294)

It was dropped without a word. It is now `UnknownSlotBinding`, with the
nearest slot or emit suggested. A callee's layout is validated with its
package's exports as known tags.
