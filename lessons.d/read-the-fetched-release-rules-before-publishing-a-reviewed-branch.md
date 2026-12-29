---
category: Repo policy / workflow reminders
---

# Read the fetched release rules before publishing a reviewed branch

The TypeScript F11 release used the warehouse scan from the branch's
starting revision. Fetching `main` before the push refreshed the merge
comparison, while the scan itself still used the older instructions.
The updated release rules checked commit identities as well as patch text.

After fetching `origin/main`, read its release requirements before
publishing. Check the author and committer metadata on the whole candidate
history and run the current warehouse preflight on the exact reviewed SHA.
If a replacement is needed after publication, replay onto a fresh branch.
