### Fixed — a `state-when-` the stylesheet does not declare fails the build (#23294)

Emitters skipped a `part:state` miss without a word. The check runs on the
composed layout and merged style. A build with no styled part is exempt. A
bare kernel name is no longer qualified to a sibling export of that name.
