### Security

- `innerHTML` is now an allow-list of elements, attributes, URL schemes and
  nesting, closing mutation XSS through SVG `textarea`, `desc` and `title`, and
  SVG animation elements (CWE-79, CWE-116).
- A style value ending in an escaped space no longer loses it and swallows the
  next declaration (CWE-74).

### Fixed

- `innerHTML` on a `select` or `optgroup` selects the option a browser would.
- `display` and `visibility` keywords are read without regard to case, and
  unknown ones are ignored.
- `hidden` refuses a receiver that is not an HTML element.
- Emptying a select settles it once.
