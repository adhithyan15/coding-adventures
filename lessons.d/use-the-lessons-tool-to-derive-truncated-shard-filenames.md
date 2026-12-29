---
category: Repo policy / workflow reminders
---

# Use the lessons tool to derive truncated shard filenames

The Rosie slice initially hand-named a long sparse-policy lesson using its
entire title. The lessons validator refused it because the repository derives
and truncates slugs to its own length limit. Renaming to that derived slug
made the unchanged lesson valid.

Create lessons with `code/scripts/lessons.py new` and fill the returned file.
Do not guess the filename from a long heading. Validate the lesson set before
staging, so a naming error cannot be mistaken for completed qualification.
