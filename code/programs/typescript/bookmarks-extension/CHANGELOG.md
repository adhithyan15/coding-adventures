# Changelog

All notable changes to the bookmarks-extension will be documented in this file.

## [Unreleased]

- **Security:** `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

## [0.1.0] - 2026-03-30

### Added
- Initial release
- BookmarkStorage interface with pluggable backend architecture
- IndexedDB storage backend (default)
- Popup UI with add/edit view and bookmarks list view
- Search/filter bookmarks
- Cross-browser support (Chrome, Firefox, Safari)
- Release workflow for automated builds
