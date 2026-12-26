## 0.2.0 - the coverage guard reads the explicit source list

- The guard takes its expected files from the package's `tsconfig.json`
  `"files"` list and no longer lists `src/`, so `fs:list` is gone.
- Interim: that list moves into the package's Kiln change-log declarations,
  with tombstones for removed files, when it joins Kiln (KILN22 slice 2 onward).
