### Gate BLE receipt uploads on completed private staging

- Claim a new 0700 runner-temp stage directory and reject existing paths,
  including empty directories.
- Emit `upload_ready=true` after all available receipt bytes have been staged
  safely, including diagnostics from a selected build whose receipt
  qualification fails; the staging command still exits nonzero for that
  failure. Gate the pinned artifact uploader on readiness.
- Add regression coverage for stale stage reuse, boundary-copy races, readiness
  failures, and the workflow gate. This changes receipt retention only; it
  makes no claim about physical BLE behavior.
