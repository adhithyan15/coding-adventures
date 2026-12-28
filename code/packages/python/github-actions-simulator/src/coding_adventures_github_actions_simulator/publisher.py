"""The publish loop of ``code/scripts/deploy_gh_pages.py``, as a coroutine.

::

    shallow clone the tip -> copy (keeping what is there) -> commit -> push
                                  ^                                    |
                                  |      replay on the new tip         v
                                  +------ only others changed <----- fetch

A refused or broken push is followed by a fetch, and then:

==========================================  ==================================
what the branch looks like now              what happens
==========================================  ==================================
its tip is our own commit                   success (only the reply was lost)
the tip moved and our directory changed     fail; nothing is overwritten
the tip moved, only other directories       reset to it, copy again, push again
it did not move, or the fetch failed too    push the same commit again
==========================================  ==================================

There are five pushes at most.  The script waits 2, 4, 8 and 16 seconds
between them; the inline script the app generator writes waits 1, 2, 3 and 4.

The coroutine never sleeps and never reads a clock.  It *yields* each wait, so
the simulator turns it into virtual time and other runs can act in between.
The first value it yields is ``None``: the clone is done and the step's own
running time passes now.  It draws no random numbers; the script has no jitter.

The model is not taken on trust: ``test_deploy_workflow_simulation.py`` runs
the real script and the real inline script against a repository on disk and
compares them with this coroutine, fault by fault.
"""

from __future__ import annotations

from collections.abc import Callable, Generator, Mapping
from dataclasses import dataclass

from .fakes import GhPagesRemote


@dataclass(frozen=True)
class Policy:
    """How one publisher retries."""

    name: str
    delay: Callable[[int], float]  # seconds to wait after push number n
    attempts: int = 5
    creates_branch: bool = False  # can it make the first `gh-pages` commit?


SCRIPT = Policy("script", lambda push: 2.0**push)
INLINE = Policy("inline", float, creates_branch=True)


@dataclass(frozen=True)
class Outcome:
    status: str  # published | up-to-date | failed
    why: str = ""
    pushes: int = 0


def _directory(tree: Mapping[str, str], destination: str) -> dict[str, str]:
    """What ``git ls-tree <commit> -- <destination>`` compares."""
    return {p: b for p, b in tree.items() if p.startswith(f"{destination}/")}


def publish(
    remote: GhPagesRemote,
    destination: str,
    files: tuple[tuple[str, str], ...],
    run_id: str,
    attempt: int = 1,
    policy: Policy = SCRIPT,
    writable: bool = True,
    landed: Callable[[int], None] = lambda commit: None,
) -> Generator[float | None, None, Outcome]:
    """Publish ``files`` under ``destination``.

    ``landed`` is called the moment the branch moves to our commit, whatever
    the caller is told afterwards.  ``writable`` is the job token's permission.
    """
    if "clone_failure" in remote.faults_for(run_id, attempt, 0):
        yield None
        return Outcome("failed", "git clone failed")
    if not remote.exists and not policy.creates_branch:
        yield None
        return Outcome("failed", "git clone failed: there is no gh-pages branch")
    base = remote.head if remote.exists else None
    yield None
    ours: int | None = None
    reported: set[int] = set()  # commits `landed` has been told about
    why = ""
    for push in range(1, policy.attempts + 1):
        if ours is None:
            tree = remote.tree(base)
            tree.update({f"{destination}/{name}": blob for name, blob in files})
            tree.setdefault(".nojekyll", "")
            if tree == remote.tree(base):
                return Outcome("up-to-date", pushes=push - 1)
            ours = remote.commit(base, tree)
        faults = remote.faults_for(run_id, attempt, push)
        if "competing_writer" in faults:
            remote.write({f"elsewhere/{run_id}-{push}": "rival"})
        if "competing_same" in faults:
            remote.write({f"{destination}/rival-{run_id}-{push}": "rival"})
        if "forbidden" in faults or not writable:
            why = "403: the token may not push"
        elif "network_before" in faults:
            why = "network failure before the ref was updated"
        # Pushing a commit the branch already points at (a lost reply followed
        # by a failed fetch) is "Everything up-to-date": git exits 0.
        elif ours != remote.head and not remote.push(ours):
            why = "rejected: non-fast-forward"
        else:
            if ours not in reported:
                reported.add(ours)
                landed(ours)
            if "network_after" not in faults:
                return Outcome("published", pushes=push)
            why = "network failure after the ref was updated"
        if "writer_after_push" in faults:
            remote.write({f"elsewhere/{run_id}-after-{push}": "rival"})
        tip = None
        if "fetch_failure" not in faults and remote.exists:
            tip = remote.head
        if tip == ours:
            return Outcome("published", pushes=push)
        if tip is not None and tip != base:
            before = _directory(remote.tree(base), destination)
            if before != _directory(remote.tree(tip), destination):
                return Outcome("failed", f"another deploy changed {destination}/", push)
            base, ours = tip, None
        if push < policy.attempts:
            yield policy.delay(push)
    return Outcome(
        "failed",
        f"gave up after {policy.attempts} failed pushes: {why}",
        policy.attempts,
    )
