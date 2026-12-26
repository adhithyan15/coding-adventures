## 2026-10-10 (HostDraggable preserves inherited text presentation)

- Supported `color` and `font-size` declarations on `HostDraggable` now reach
  descendant `Text` nodes while more-specific text parts still win.
- The exact `overflow: hidden` / `text-overflow: ellipsis` /
  `white-space: nowrap` combination now clips the drag surface and emits Qt's
  single-line right elision. Partial and unsupported values remain explicit
  degradations (#17146).

