### Fixed - project-shell named node-slot mounting

Generated Web Component shells now recognize `node` and component props from
`window.mosaicHost`, attach host-provided `Element` values to the component's
light DOM with the declared `slot` name, and replace only the prior host-owned
element on refresh. `HostSurface` named slots can now receive real content in a
runnable shell instead of a stringified attribute.

