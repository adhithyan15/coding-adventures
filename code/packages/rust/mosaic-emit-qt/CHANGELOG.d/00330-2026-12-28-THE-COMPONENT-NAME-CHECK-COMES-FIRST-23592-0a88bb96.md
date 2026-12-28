### Fixed — the component name check comes first (#23592)

A layout written for another component is refused with `ComponentNameMismatch`
before the variant name or typography is checked.

`InvalidLayoutVariant` messages now repeat the component, variant and QML type
names bounded and escaped, through `moslayout_compiler::echo_name`.
