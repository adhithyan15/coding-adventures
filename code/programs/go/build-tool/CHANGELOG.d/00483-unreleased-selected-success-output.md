- Add the opt-in `-show-success-output <package>` selector for CI diagnostics.
  When the exact selected package builds successfully, print its already
  captured stdout and stderr after the normal report. The default report and
  failure output remain unchanged; the option does not alter package
  selection, execution, or exit status. On GitHub Actions, fresh cryptographic
  stop-commands tokens keep captured test text from being parsed as runner
  commands; token-generation failure suppresses only the optional output.
