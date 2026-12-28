### [Unreleased] `tar` reads long names whole or not at all (#24043)

#### Security

- `-t` and `-x` ignored the ustar `prefix` field, so a long path was listed and
  extracted under its last part. Two members could collapse onto one file, one
  silently overwriting the other. `prefix` and `name` are now joined, and every
  safety check applies to the joined name.
- A non-empty prefix field under any other magic rejects the archive.
- `-t` printed the shortened names of GNU long-name and pax archives as if
  they were real. It now reports those headers and exits 2. After a GNU long
  name the next entry is not listed; at a pax header the listing stops. So GNU
  pax archives and `git archive` tarballs list nothing until #23044. `-x`
  already refused all of these.
