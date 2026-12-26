### Added — `check_component_name` refuses a header for another component (#23294)

The ambiguity rule exempts a layout's own name, which it reads from the
`layout <Name>` header. `ComponentNameMismatch` keeps a copied file with the
old header from passing a bare kernel name off as that exemption.
