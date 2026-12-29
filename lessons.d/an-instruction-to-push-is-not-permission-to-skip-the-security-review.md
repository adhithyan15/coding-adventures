---
category: Repo policy / workflow reminders
---

# An instruction to push is not permission to skip the security review

On 2026-12-26 the owner said "push all your branches", and a session pushed two
branches after only a secret scan. The owner corrected it: "Just because I had
asked you to push doesn't mean you get to YOLO on security reviews. So, please
review any code before you push".

Run `/security-review` on exactly the commits a push publishes, warehouse backup
pushes included, however the push was asked for. The warehouse waives the CI
gate, not the review. See
[CI-S19](../code/specs/CI-S19-warehouse-pattern.md).
