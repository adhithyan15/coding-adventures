### VER35ee: validate bounded symbolic mapping graphs

Added original-ELF symbolic graph validation atop unchanged region data.
Require consistent observed target operators, region-root reachability and
acyclic expression dependencies; validate unique/nonempty/acyclic expansion
targets in the virtual-file space. Iterative traversal and dependency orders
avoid recursion/path expansion; sparse counter storage is sized by observed
terms rather than maximum IDs. Preserve immutable per-raw-function contexts
and private fresh descriptions. Literal/deep/real combined-limit controls keep
values/profile/source/universe/effect/origin/eligibility unresolved. No native
execution or package qualification operation.
