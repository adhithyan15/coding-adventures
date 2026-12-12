# B+ empty right leaf capture

`Plan` validates the full catalog-rooted B+ image, captures the selected
root-to-leaf path, reads the previous child in the selected parent, and passes
the three owned images to the pure empty-right-leaf planner. It returns the
replacement leaf and parent images plus the retired page ID. Every read error
is preserved, refusals return a zero plan, and the operation performs no writes
or flushes. The caller holds its serialized tree interval across validation
and capture.

Run `sh BUILD` from this directory.
