---
category: Repo policy / workflow reminders
---

# Check the working directory before creating package-relative publication files

### Failure

A publication command used repository-relative output names while its working
directory was already the package root. File creation failed and unittest found
zero tests. That output is failure, never validation evidence.

### Correction

Use one explicit root per command and paths relative to it. Check the resulting
files and require a nonzero expected test count. The corrected isolated package
suite ran four tests with100% line/branch coverage; no frozen research files were
touched by the failed command.
