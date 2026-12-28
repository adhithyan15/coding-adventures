# Multics (1965) · What should a community share?

Two people call the same procedure. How many copies of its code should
they pay for in memory? What happens if neither takes the branch that
prints an error? Corbató and Vyssotsky proposed sharing a single copy
of unchanging code and fetching missing pages only when needed. A
procedure can have a name and an address long before all its bytes
occupy core memory.

## Which paper?

F. J. Corbató and V. A. Vyssotsky, *Introduction and Overview of the
Multics System*, [1965 Fall Joint Computer Conference, part I](https://doi.org/10.1145/1463891.1463912),
AFIPS Conference Proceedings 27, [pp. 185–196](https://multicians.org/biblio.html).
This is the overview at the head of [six conference papers](https://www.multicians.org/papers.html).
The companion papers give the detailed mechanisms.

The [full text consulted](https://www.multicians.org/fjcc1.html) is a
public HTML transcription with added links. Its headings and list items
locate passages. It lacks printed page breaks. The [seven proposed
claims](../../specs/data/papers/citations/1965-01-multics.json) identify
the exact response and byte ranges including markup. The page range
above identifies the article as a whole. Redistribution rights remain
unverified, so these citations carry no local copy or Adj verification
credit.

## The proposal

**The scarce resource was also the user's time.** In *Introduction* the
authors draw on Project MAC's experience. A programmer could edit,
compile, debug and try again in one session. *System Requirements*
takes the next step. Each new tool could become part of the working
environment of many more people (`m65-sharing`). The design target was
a utility available around the clock (`m65-utility`).

**Naming, binding and residency answer different questions.** Under
*Design Features Of The Software*, a symbolic reference could be bound
when first needed (`m65-binding`). Under *Design Features Of The
Hardware*, a segment was visible to a program, while the supervisor
chose the resident pages (`m65-segments`, `m65-demand`). A shared
procedure could occupy one copy in core (`m65-one-copy`). Callers
still needed private working space. In the terminology of the paper a
pure procedure leaves its own code intact. This says nothing about
whether it performs I/O.

The GE 635 needed changes for the GE 645, including support for the
segment and word addressing model. Core was limited, and a missing
page could put secondary storage on the interactive path. Paying that
cost only when needed made sense for a seldom-used diagnostic. Under
heavy competing demand, the same policy could put repeated delays on
a common path. The overview itself credits Atlas for paging.

## What happened in service?

Corbató, Clingen and Saltzer's [*Multics — The First Seven Years*](https://www.multicians.org/f7y.html)
(1972) gives an operating team's retrospective. Its *Current Status*
section dates general service at MIT to October 1969. At the time of
the report, MIT offered users 22 hours a day, seven days a week,
and logged an average of one to two system crashes per day. The authors
report about 500 registered subscribers and rate one configuration at
about 55 demanding simultaneous users. Registrations, simultaneous load
and availability measure different things. The 1965 estimate of a few
hundred concurrent users assumed a particular workload (`m65-capacity`).

The same report's *Modular division of responsibility*, figure 1,
shows a supervisor segment shared between processes and private
segments backed by demand paging. The team describes choosing segmented
virtual memory as the file system itself. *Automatically managed
multilevel memory* still describes a proposed strategy for moving
material from drum to disk. Operational demand paging and a proposed
replacement policy had different evidence even in 1972.

## What became ordinary?

Today [Linux mmap(2)](https://man7.org/linux/man-pages/man2/mmap.2.html)
offers file-backed mappings and `MAP_SHARED`. Python exposes [read-only
mappings](https://docs.python.org/3/library/mmap.html) as a standard
library facility. [Linux dlopen(3)](https://man7.org/linux/man-pages/man3/dlopen.3.html)
documents lazy and immediate resolution, with lazy resolution applying
to function references. These examples establish availability of
individual techniques. They leave direct descent and adoption rates
open. An application still explicitly chooses which files to map.
The more ambitious idea of giving an entire persistent collection the
same addressing model as working memory remains interesting here.

## A small experiment for paper readers

A reader with a previously validated, immutable CAS object and several
known byte ranges can select the ranges from a full buffer, request
them individually with [pread(2)](https://man7.org/linux/man-pages/man2/pread.2.html),
or map once and slice. Commodity virtual memory and file-backed
mappings let us test this choice without special hardware.

[The synthetic comparison](./1965-01-multics-reads.md) reports
end-to-end batch latency, including opening, mapping, copying
the requested bytes and teardown. All three strategies returned identical bytes. The
hypothesis is that mapping beats both alternatives for many short
references to a large warm object. One tiny request can favor a single
positional read. Full verification still has to examine the entire
object. A partial read provides no shortcut to that guarantee.

A Wayback demonstration could let two readers open one procedure, then
take different branches. Show the page both use, the page only one
touches, and the cost of evicting the first. Label simulated page
events separately from historical timings.

## Recheck the external references

From the repository root, with network access, check the transcription
in memory. A site edit can change the digest. Review the new edition
before moving any pins. Matching digests establish byte identity.
Judging the paraphrases still requires reading the passages.

```bash
set -o pipefail
curl -fsSL --max-time 30 --proto "=https" --proto-redir "=https" https://www.multicians.org/fjcc1.html | python3 -c '
import hashlib, json, sys
from pathlib import Path
record = json.loads(Path("code/specs/data/papers/citations/1965-01-multics.json").read_text(encoding="utf-8"))
body = sys.stdin.buffer.read(record["bytes"] + 1)
def digest(data):
    return hashlib.sha256(data).hexdigest()
if len(body) != record["bytes"] or digest(body) != record["sha256"]:
    sys.exit("Transcription changed")
seen = set()
for claim in record["claims"]:
    a, b = claim["range"]
    if not 0 <= a < b <= len(body) or digest(body[a:b]) != claim["span_sha256"]:
        sys.exit("Invalid range " + claim["id"])
    seen.add(claim["id"])
if len(seen) != len(record["claims"]) or len(seen) != 7:
    sys.exit("Unexpected claim inventory")
print(len(seen), "external spans checked")
'
```
