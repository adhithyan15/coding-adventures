## Unreleased

- The XAML launch test now installs the bridge DLL beside the built executable
  instead of in the generated project folder, which the build does not copy
  from. The launched app failed with `DllNotFoundException`.
