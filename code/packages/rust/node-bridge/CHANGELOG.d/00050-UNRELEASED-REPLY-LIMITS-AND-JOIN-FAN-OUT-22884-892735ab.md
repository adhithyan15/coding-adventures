## [Unreleased] — Reply limits and JOIN fan-out (#22884)

### Security

- `vec_str_from_js` and `strict_vec_str_from_js` throw when a string copy runs
  out of memory, where they skipped the element or reported a wrong type.
