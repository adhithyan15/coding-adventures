- Report `JsonSchema::Any` and `allow_unknown_fields` positions separately as
  *unverifiable* rather than clean. Eleven built-ins declare one, including
  `job.install`'s `spec: Any`, which accepts `{"run_as_agent_id": "peer-7"}`
  and reports no violation. S-I7's "the agent cannot supply one" is established
  only for tools absent from that list, and conflating a hole with a pass would
  have let "no violations" read as "the rule holds".
