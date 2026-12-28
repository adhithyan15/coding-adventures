## [Unreleased] — terminal output rollback boundaries

- Add a fixed SCR 1023 terminal-output overflow fixture proving that transactional `run` rolls back its whole entry frame while failed atomic `step` preserves the earlier successful prefix, then patch and replay both schedules against independent full-state and trace expectations.
