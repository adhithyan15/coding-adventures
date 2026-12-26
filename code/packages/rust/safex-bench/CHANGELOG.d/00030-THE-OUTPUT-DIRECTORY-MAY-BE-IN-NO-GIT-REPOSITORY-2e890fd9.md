## The output directory may be in no git repository

- `bench.sh` refuses an output directory inside any git work tree, not only
  this one, so raw third-party patterns cannot be committed by accident.
- `required_capabilities.json` declares the environment variables read.
