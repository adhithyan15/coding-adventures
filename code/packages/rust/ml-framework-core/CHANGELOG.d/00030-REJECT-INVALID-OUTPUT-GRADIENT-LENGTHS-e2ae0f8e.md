## Reject invalid output gradient lengths

Validate the supplied gradient length before reverse-mode traversal. A
shape error leaves existing leaf gradients intact.
