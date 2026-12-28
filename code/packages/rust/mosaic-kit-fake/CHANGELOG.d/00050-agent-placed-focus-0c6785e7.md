## Security: agent-placed focus is marked (review M1b)

- `Mounted` marks focus an agent placed; `Enter` and `Space` then dispatch `PersonAtAgentFocus` and record `RecordedBy::PersonAtAgentFocus`, until a person moves focus.
