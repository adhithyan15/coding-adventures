# A copied Store must share quotas, identity, and handle ownership

When an exported Store value is copyable, putting maps in shared references
while leaving counters or high-water IDs as scalar fields lets serialized
copies diverge. A copy can admit more live records than the shared backend
quota allows. Put counters, maps, active handles, terminal state, and backend
in one private owner object; handles should retain that issuing owner rather
than the wrapper that can later be reassigned. Test aliases before and after
resource creation, wrapper reassignment, and shared Close.

category: Security boundaries
