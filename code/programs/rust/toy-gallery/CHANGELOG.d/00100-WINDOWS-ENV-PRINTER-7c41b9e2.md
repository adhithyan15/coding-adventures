## Windows environment printer

- The CWE-426 environment test failed on Windows with `RunError::Spawn`. It
  ran `cmd.exe /C set`, and the runner now refuses any argument list but the
  tool's own (CWE-88), so no child was started. The test now writes a batch
  file that runs `set` and starts it with `djpeg`'s constant arguments, as the
  Unix half does with a shell script. The runner is unchanged and the child
  still gets an empty environment. The test also requires the interpreter's own
  variable in the output, so a printer that prints nothing cannot pass.
- The CWE-88 argument test named `/bin/true`, which is not an absolute path on
  Windows, so it passed there without reaching the argument check. It now names
  the toy-gallery binary and first shows that the correct arguments run.
