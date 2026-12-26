### Added -- `HostNavigationSplit` semantic web lowering (UI29-6, #15666)

`HostNavigationSplit` now emits a named `<nav>` pane and `<section>` detail in
a flex wrapper. The preferred pane width becomes its flex basis; UI48 retains
ownership of future runtime collapse.

