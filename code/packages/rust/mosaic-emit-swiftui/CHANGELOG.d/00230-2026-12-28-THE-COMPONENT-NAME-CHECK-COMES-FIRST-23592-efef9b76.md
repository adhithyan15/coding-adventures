### Fixed — the component name check comes first (#23592)

A layout written for another component is refused with `ComponentNameMismatch`
before typography is validated. It could previously be reported as
`InvalidTypography`.
