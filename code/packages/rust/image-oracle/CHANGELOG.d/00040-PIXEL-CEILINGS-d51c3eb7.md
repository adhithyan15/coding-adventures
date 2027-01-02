## [Unreleased] - pixel ceilings (image-oracle)

- `pixels` rows are only reported as too loose when the reference is the stored
  one (`ReferenceDecoder::is_stored`, default `false`). A live tool that
  disagrees less than the ceiling no longer fails the run; one that disagrees
  more still does.
