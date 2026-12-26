# Notes for `wave2-k8-literacy-foundations`

One file per entry. The numeric prefix gives the order: the highest number is listed first, as the
newest entry. A new entry is a new file with a higher prefix. Do not append to an existing file, and
do not put prose back into the `notes` field of `../../adj-curriculum-loop-state.json`.

The files were split from that field byte for byte (#14753). Joining them in descending prefix order
gives the old string exactly:

```sh
ls [0-9]*.md | sort -r | while read -r f; do cat "$f"; done
```
