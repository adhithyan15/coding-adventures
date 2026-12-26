## Unreleased

### Added
- `parse_css_recovering`: CSS Syntax Level 3 error recovery. One construct the
  grammar refuses (a declaration, rule or at-rule, or one nested past the depth
  limit) is dropped alone and reported, never the whole stylesheet (#23270).
  Sheets the strict parser accepts give the identical tree.
