<!-- state-diagram:lease -->
```mermaid
stateDiagram-v2
    state "acked" as acked
    state "dead-lettered" as dead_lettered
    state "leased" as leased
    state "ready" as ready
    [*] --> ready
    leased --> acked : ack [token_is_current]
    leased --> leased : ack / report_stale
    leased --> ready : expire [attempts_left] / requeue
    leased --> dead_lettered : expire / dead_letter, report_stale
    ready --> leased : claim / issue_token
    acked --> [*]
    dead_lettered --> [*]
```
<!-- /state-diagram -->
