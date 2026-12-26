## The record keeps PersonAtAgentFocus (re-review INFO-4)

- `AgentHost::dispatch` no longer logs it as `Person`. `RecordedBy::PersonAtAgentFocus` carries an `Option<GrantId>`.
