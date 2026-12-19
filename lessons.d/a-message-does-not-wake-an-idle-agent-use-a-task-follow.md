---
category: Repo policy / workflow reminders
---

# A message does not wake an idle agent; use a task follow-up and verify status

I used `send_message` to ask an idle agent to continue and then described the
work as underway. `send_message` delivers text but does not trigger a new turn;
the agent remained idle. That made the coordination status sound more advanced
than it was.

Use `followup_task` when the recipient is idle and must resume work. Then check
`list_agents` (or wait for the agent's response) before reporting that it has
started. Use `send_message` for a note to an agent that is already running, or
for information that does not require a new turn.
