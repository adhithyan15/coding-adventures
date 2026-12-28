### Fixed — the component name check comes first (#23592)

A layout written for another component is refused with `ComponentNameMismatch`
before anything else happens: before the dialog id counter is reset and before
`font-size` is validated. It could previously be reported as a typography
error.
