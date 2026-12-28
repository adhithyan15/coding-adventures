## Unreleased guarded transducers

- The generated constructor of a transducer with guards takes an
  `Arc<dyn GuardEvaluator>` (#24140). Unguarded constructors keep their
  signature; transducer constructors now convert the typed error to `String`.

