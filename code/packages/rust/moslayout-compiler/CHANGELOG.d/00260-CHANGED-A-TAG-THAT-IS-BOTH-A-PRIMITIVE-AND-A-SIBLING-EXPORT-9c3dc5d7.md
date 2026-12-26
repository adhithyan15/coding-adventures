### Changed — a tag that is both a primitive and a sibling export is refused (#23294)

`compile_with_components` and `validate_with_components` take the
`EnclosingPackage` (name and exports), so the error can say how to write the
component.
