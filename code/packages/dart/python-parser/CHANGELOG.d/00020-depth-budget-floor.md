# A zero or negative depth budget is a budget refusal

`FrontendBudgets.maxRuleDepth` is now clamped to `1..190`, not just `..190`. The shared Dart grammar parser now refuses a `maxDepth` below 1 with a `RangeError` (#22210), so `parsePythonAt` with `maxRuleDepth: 0` or a negative value used to throw that raw `RangeError` instead of the documented `PythonFrontendError`. It now reports `PythonBudgetExceeded` ("parser rule depth"), which is what a zero budget gave before #22210. A test covers 0 and -5. Found by the #22210 security review.
