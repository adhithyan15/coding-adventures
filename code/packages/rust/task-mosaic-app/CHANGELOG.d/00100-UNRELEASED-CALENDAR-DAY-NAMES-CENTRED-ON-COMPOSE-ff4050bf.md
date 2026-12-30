## [Unreleased] — Calendar day names centred on Compose

- No code change here. On Compose a `Text`'s `text-align` is now lowered
  (`mosaic-emit-compose`), so the Calendar view's Sun–Sat names are
  centred over their columns as on the web. Only `03c-calendar` changes;
  `TaskAppUiTest` still passes.

