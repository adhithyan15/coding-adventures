## Unreleased

### Changed

- **Breaking:** `TableHost` also needs `computedStyle`, and `CanvasHost`
  `observeResize`; `useCanvasTheme` takes `computedStyle` first. The library no
  longer reads `getComputedStyle` or `ResizeObserver` itself, and a host
  without resize reports can no longer be silently skipped.
- **Behaviour:** a style value longer than 1,024 characters, or one that is no
  string, gives the default; a reported width that is negative, `NaN` or
  infinite is ignored, and one above 16,384 is capped.
- **Behaviour:** `CanvasTable` now redraws when its container is resized, at
  most once per animation frame. `CanvasHost` needs `frames` for that.
- **Behaviour:** the container's first width is capped like a reported one, and
  a canvas that would pass 32,767 device pixels in width or height is scaled by
  less instead of going blank.
- Removed two theme fallbacks that could never be reached (`color` after
  `--body-text`, `--tab-active` after `--panel-header`): each followed a value
  that already had a default.
