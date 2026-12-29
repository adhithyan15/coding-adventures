- The end-to-end tests drive a host's launch with repeated `start` calls, as
  the reconciler does, now that the supervisor verifies the package off the
  caller's lock (#22681). With a single `start` no host was ever launched.
