### Fixed — the Find button dims when disabled (#23294)

`find-button` had `state-when-disabled` in the layout but no `part` block in
either theme, so the state was dropped. It now has the same style as the
other toolbar buttons.
