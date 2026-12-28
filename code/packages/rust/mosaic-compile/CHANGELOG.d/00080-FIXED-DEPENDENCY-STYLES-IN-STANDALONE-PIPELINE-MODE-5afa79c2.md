### Fixed - dependency styles in standalone pipeline mode

Standalone `--interface` / `--layout` / `--style` builds now use the same
package-composition API as `mosaic-compile pkg`. Qualified dependency layouts
and their MSL styles therefore reach every backend together; reusable package
components no longer render structurally correct but unstyled outside package
mode.

