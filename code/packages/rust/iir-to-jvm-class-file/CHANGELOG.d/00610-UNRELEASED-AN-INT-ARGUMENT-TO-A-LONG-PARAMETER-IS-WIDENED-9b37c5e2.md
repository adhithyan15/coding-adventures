## Unreleased — an `int` argument to a `long` parameter is widened

- Fix: passing a comparison result to a `call` whose parameter is `i64` (an Oct
  `bool` parameter) failed to lower with an operand-stack underflow. The
  argument is now widened with `i2l`.
