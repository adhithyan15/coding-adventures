- In an acceptance run, the XAML host now appends every launch step to its
  diagnostic log, including the Rust bridge's construction steps and an
  `ApplyProps` failure. Without the diagnostic path set it behaves as before.
