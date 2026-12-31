### Record Rust extern context through consuming programs

- Use the exact library node in a consuming program’s locked Cargo graph.
  Record all effective extern names and require a separate approved native
  graph that reaches the library through normal dependencies.
