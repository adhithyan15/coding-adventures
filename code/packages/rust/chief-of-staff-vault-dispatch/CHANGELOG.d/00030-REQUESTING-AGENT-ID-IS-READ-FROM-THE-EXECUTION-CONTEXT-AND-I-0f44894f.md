- `requesting_agent_id` is read from the execution context and is only as
  trustworthy as whatever populated it. A binding relying on it must first
  establish that its host attests the field.
