---
category: CI & GitHub Actions
---

# A gh-pages deploy with keep_files: true and hashed build assets grows without bound until the Pages artifact exceeds 1 GB and every deploy times out

Every Pages deploy started timing out in `syncing_files`. The `gh-pages` branch
had grown to about 8 GB, so the Pages artifact (1.49 GB) was over the 1 GB
limit. `deploy-language-ladder.yml` published with `peaceiris/actions-gh-pages`
and `keep_files: true`, and Vite fingerprints each build's assets, so every
deploy added another ~13 MB `lesson-sources-<hash>.js` and nothing ever removed
the old ones: 1,271 stale copies by the time it failed.

`keep_files: true` is only safe for directories whose filenames are stable.
For a bundler's hashed output, replace the destination directory on each deploy
(`keep_files: false` with `destination_dir`), and watch the size of the whole
`gh-pages` tree. Check the `Uploaded artifact size ... exceeds the allowed size
of 1 GB` warning in the `deploy` job log first when Pages deploys hang.
