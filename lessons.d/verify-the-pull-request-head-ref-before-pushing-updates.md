---
category: Repo policy / workflow reminders
---
# Verify the pull request head ref before pushing updates

An approved repair commit was pushed to a newly named repair branch, which left the existing pull request pointing at its original branch. The push succeeded, but it did not update the pull request; a second push had to target the verified existing head ref.

Before updating a pull request, read its `headRefName` and expected head SHA from GitHub. Push the reviewed commit to that exact branch with an explicit refspec, then confirm the remote branch SHA and pull request head both match. A successful push to a similarly named repair branch is not evidence that the pull request changed. Keep the push fast-forward and do not force-update the reference.
