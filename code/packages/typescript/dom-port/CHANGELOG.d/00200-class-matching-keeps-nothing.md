## Unreleased

- Security (CWE-770, CWE-400): the class cache added with the linear matcher
  kept one split `Set` per element and charged one step whatever it cost. One
  1 MiB class shared by 600 elements added 5.8 GiB in one query. Class values
  are now scanned in place, nothing is cached, and each 64 characters scanned
  cost a step. `control.classListBuilds()` is gone.
