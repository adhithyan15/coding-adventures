### Fixed - preserve HostInput accessible names (#13717)

Web Component templates now retain literal, slot-backed, and expression-backed
`HostInput.a11y-label` values as escaped `aria-label` attributes.

