## [Unreleased] — Write resident F32 Add directly

Write same-shape F32 Add directly over distinct resident buffers.
Check every extent before computing and preserve the existing aliased operation path.
