- Fix the Windows RESET controls compile ("could not open 'kernel32.lib'"):
  when `LIB` is unset, forward only the validated MSVC discovery location
  variables (`ProgramFiles`, `ProgramFiles(x86)`, `ProgramW6432`,
  `ProgramData`, `SystemDrive`) into the isolated child environment so rustc
  can find the Visual Studio/Windows SDK library directories. `SystemDrive`
  must be a bare drive on the validated `SystemRoot`, and each location must equal its stock path on that
  drive (for example `C:\Program Files (x86)`, compared case-insensitively)
  and be a directory reached without a junction or symlink, because discovery executes `vswhere.exe` from there:
  UNC shares, other trees, traversal and other drives are refused. The values
  are read through `os.environ` itself, whose lookups are case-insensitive on
  Windows. Names only are recorded in receipts. Linux/macOS environments are
  unchanged.
