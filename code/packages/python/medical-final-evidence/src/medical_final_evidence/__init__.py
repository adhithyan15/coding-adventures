"""One final attempt, immutable complete bodies, no default resource authority.

The store is scoped to ONE attempt by the consumer. A receipt describes bytes;
it does not authenticate a hostile provider or establish OS durability. Native
and object-store adapters must independently enforce conditional claim/commit.
"""

from dataclasses import dataclass
from hashlib import sha256
from typing import ContextManager, Protocol

MAX_BODY = 256 * 1024 * 1024
NAMES = frozenset(
    {
        "REJECTION.json",
        "RESULT.json",
        "FAILURE.json",
        "DEPLOYMENT.json",
        "BASELINE_CONTROL.json",
        "OLD_DEV.json",
        "FRESH_DEV.json",
        *(
            f"{model}-{population}.json"
            for model in ("parent", "candidate")
            for population in ("fresh", "generation0", "generation1", "generation2", "generation3")
        ),
    }
)


@dataclass(frozen=True)
class Part:
    """Exact closed object identity; no path, bucket or SDK object is accepted."""

    name: str
    digest: str
    size: int

    def __post_init__(self):
        if (
            type(self.name) is not str
            or self.name not in NAMES | {"FINAL_STARTED.json"}
            or type(self.digest) is not str
            or len(self.digest) != 64
            or any(c not in "0123456789abcdef" for c in self.digest)
            or type(self.size) is not int
            or not 1 <= self.size <= MAX_BODY
            or self.name == "FINAL_STARTED.json"
            and self.size > 65536
        ):
            raise ValueError("invalid closed evidence descriptor")


def describe(name, payload):
    """Validate before hashing: descriptor budgets also bound CPU/input memory."""
    limit = 65536 if name == "FINAL_STARTED.json" else MAX_BODY
    if type(payload) is not bytes or not 1 <= len(payload) <= limit:
        raise ValueError("bounded nonempty evidence bytes required")
    return Part(name, sha256(payload).hexdigest(), len(payload))


class Staging(Protocol):
    def write(self, chunk: bytes) -> None:
        """Append at most65536 bytes to the privately staged descriptor."""
        ...

    def commit(self) -> Part:
        """Validate all bytes and durably publish iff absent; return exact receipt."""
        ...


class AttemptStore(Protocol):
    def claim(self, payload: bytes) -> Part:
        """Atomically/durably claim iff never used. Used/corrupt roots must raise."""
        ...

    def stage(self, part: Part) -> ContextManager[Staging]:
        """One attenuated object. Exit always releases; preserve incomplete evidence."""
        ...


class Journal:
    """Block before effects, so unknown outcomes cannot authorize another attempt.

    There is deliberately no reset. A provider that committed then lost its
    response leaves BLOCKED, just like a provider that failed before committing.
    Provider receipt mismatch is equally ambiguous. Successful staging contexts
    must exit successfully before the controller permits another object.
    """

    def __init__(self, store: AttemptStore):
        if not callable(getattr(store, "claim", None)) or not callable(
            getattr(store, "stage", None)
        ):
            raise ValueError("explicit attempt-scoped claim/staging services required")
        self._store, self._phase, self._written = store, "new", set()

    @property
    def phase(self):
        return self._phase

    def begin(self, ticket: bytes) -> Part:
        if self._phase != "new":
            raise ValueError("final attempt already used or interrupted")
        part = describe("FINAL_STARTED.json", ticket)
        self._phase = "blocked"
        receipt = self._store.claim(ticket)
        if type(receipt) is not Part or receipt != part:
            raise ValueError("conditional claim returned a different byte receipt")
        self._phase = "active"
        return part

    def write(self, name: str, payload: bytes) -> Part:
        if (
            self._phase != "active"
            or type(name) is not str
            or name not in NAMES
            or name in self._written
        ):
            raise ValueError("active attempt and unused closed evidence name required")
        part = describe(name, payload)
        self._phase = "blocked"
        self._written.add(name)
        successful_commit = False
        with self._store.stage(part) as upload:
            for start in range(0, len(payload), 65536):
                upload.write(payload[start : start + 65536])
            receipt = upload.commit()
            if type(receipt) is not Part or receipt != part:
                raise ValueError("complete immutable publication receipt differs")
            successful_commit = True
        # A context may suppress an exception from write/commit/validation.
        # Successful context exit alone therefore cannot prove publication.
        if not successful_commit:
            raise ValueError("staging context suppressed an incomplete publication")
        self._phase = "active"
        return part
