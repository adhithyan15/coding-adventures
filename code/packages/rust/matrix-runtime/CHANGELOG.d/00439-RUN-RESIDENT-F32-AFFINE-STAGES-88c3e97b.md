## [Unreleased] — Run resident F32 affine stages

Dispatch native matrix multiplication and bias addition separately using
the same resident intermediate. Verify both completion replies before
reading the final staging buffer for publication.
