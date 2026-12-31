---
category: Repo policy / workflow reminders
---

# Assign one poster and inspect queue comments before retrying a request

For the C# graph bipartite release, two agents posted the same formal
`queue-request v1` to [#23732](https://github.com/adhithyan15/coding-adventures/issues/23732)
without a single acknowledged posting owner. The earlier
[request](https://github.com/adhithyan15/coding-adventures/issues/23732#issuecomment-8234774336)
was retained; the later duplicate comment `8234775411` was removed after its
body was checked byte-for-byte against the first and the branch had no opened
PR. Two live comments for one branch and head could have led to duplicate
coordinator admissions.

Assign exactly one poster before preparing the handoff. The implementer sends
the reviewed draft path, content hash, exact remote branch and head, and
preflight receipt; the designated poster explicitly acknowledges ownership.
Only that poster submits the comment, fetches the returned URL, compares its
body byte-for-byte with the approved draft, and confirms exactly one active
request for the branch and head. If a post times out
or the response is unclear, inspect the remote issue comments for that branch
and head before retrying. A missing local acknowledgment is not evidence that
GitHub did not receive the first request. If a duplicate exists, compare the
full bodies and exact heads before removing only the known extra comment.
