## [Unreleased] - cheaper occurs-check

- The occurs-check walks by reference instead of copying each subterm, and
  `Term::node_weight` gives the copy cost of one node.

