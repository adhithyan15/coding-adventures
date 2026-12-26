- Generated deploy workflows build with read access only and publish from a
  second job. They and the generated `BUILD` files use `npm ci`; the generated
  README and the CLI say to create and commit `package-lock.json` once.
  Actions in the generated build job are pinned to commit SHAs.
