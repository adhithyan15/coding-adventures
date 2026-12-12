### Added VER35a candidate byte identity capture

- Add the internal `ver35_candidate.py` capture/check tool, canonical versioned input identities, bounded descriptor-relative no-follow reads, and exact recapture comparison. Reject malformed identities, duplicate names, linked/special/oversized/changing inputs and altered or noncanonical records.
- Register regression controls through the portfolio-check shard and document host support and immutable-staging requirements.
- Keep evidence authenticity, source/artifact correspondence, release eligibility and hardware approval separate: this tool records identities and grants no publication authority. Tracked in #21171, part of #21161.
