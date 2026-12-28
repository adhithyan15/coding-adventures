---
category: Repo policy / workflow reminders
---

# A lesson file must keep its canonical title-derived filename

The lessons validator derives a bounded slug from each lesson title and rejects
files whose name does not match it. A correct lesson body with a hand-written
or overlong filename still fails repository policy. Generate lesson paths with
`code/scripts/lessons.py new` and validate the target lessons directory after
adding or renaming a shard.
