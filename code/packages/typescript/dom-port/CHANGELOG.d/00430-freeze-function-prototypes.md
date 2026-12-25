## Unreleased

- Security (CWE-471): the `.prototype` object of each exported function
  declaration was left unfrozen, so one holder of the function could leave
  data there for another, or change what an object made from it says. All are
  now frozen.
