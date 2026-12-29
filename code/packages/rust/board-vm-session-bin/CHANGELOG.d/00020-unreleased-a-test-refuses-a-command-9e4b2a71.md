### Security

- A test fails if the program's sources name anything in `std::process` but
  `ExitCode`. The analyzer cannot: it declares `proc:exec` for `ExitCode`.
