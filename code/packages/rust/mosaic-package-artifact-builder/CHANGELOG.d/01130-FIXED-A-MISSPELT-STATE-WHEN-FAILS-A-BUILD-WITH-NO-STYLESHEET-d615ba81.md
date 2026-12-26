### Fixed — a misspelt `state-when-` fails a build with no stylesheet too (#23294)

The state must be built in or a value of one of the component's `one-of`
slots, whether or not anything is styled. When a caller-named component root
loses its component's state, the report names that component's layout.
