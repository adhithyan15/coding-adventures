### [Unreleased] Tests that timed out on a busy machine (#24004)

#### Fixed

- A `df` test started seven programs one after another, and two `-c` tests
  two or three, inside one five-second limit. With several suites running at
  once they timed out. Each test now starts one program.
