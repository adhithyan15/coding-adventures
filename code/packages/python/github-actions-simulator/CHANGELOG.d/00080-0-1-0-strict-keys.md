### Security

- Duplicate keys are compared after construction, so `on:`, `true:`, `yes:`
  and `"on":` are one key. Before, the last spelling silently won. Merge keys
  (`<<`) and unhashable keys are refused.
