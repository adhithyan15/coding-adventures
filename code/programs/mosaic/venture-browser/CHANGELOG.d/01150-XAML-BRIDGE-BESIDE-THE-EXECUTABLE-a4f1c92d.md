- `scripts/build-all.ps1` now copies `venture_browser_windows.dll` beside the
  built `VentureChrome.exe`. It copied it into the generated project folder,
  from which `dotnet build` stopped taking it when the project's `*.dll` glob
  was narrowed, so the app failed with `DllNotFoundException`. In an acceptance
  run, the XAML host also records which file it could not load and whether that
  file is beside the executable.
