---
category: Repo policy / workflow reminders
---

# Use followup_task to restart completed agent work

`send_message` can deliver a note to an active agent, but it does not restart an
agent whose turn has completed. When a new piece of work must begin on an idle
agent, use `followup_task`; check the agent status first so the request is
triggered instead of left queued without a running turn.
