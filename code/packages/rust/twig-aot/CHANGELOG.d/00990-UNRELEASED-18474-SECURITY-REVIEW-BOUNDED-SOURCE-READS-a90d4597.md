## Unreleased — #18474 security review: bounded source reads

- **Every `compile_file_*` entry point and `emit_object_to_disk` read the
  source with `std::fs::read_to_string`**, so a huge file was read whole,
  `/dev/zero` never returned and a FIFO blocked forever. They now read
  through `read_twig_source` (`bounded-source-file`, limit
  `twig_ir_compiler::MAX_SOURCE_BYTES`): only a regular file, size checked
  first, at most 1 MiB + 1 bytes read. Errors stay `AotError::Io`
  (`InvalidInput` / `FileTooLarge`).
- Test `source_files_are_read_within_the_budget`: a sparse file one byte
  over and a directory are refused; a file of exactly 1 MiB compiles.

