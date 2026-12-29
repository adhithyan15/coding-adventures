- In an acceptance run, the XAML host now appends every launch step to its
  diagnostic log: a `launch-started` marker, the Rust bridge's construction
  steps, its own steps, and the exception type of an `ApplyProps` failure.
  Writing the log never throws, including into the bridge's callback. Without
  the diagnostic path set, no line is built and the host behaves as before.
