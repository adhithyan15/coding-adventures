# Medical expert paging

This package connects a router's exact ordered expert registry to immutable expert
artifacts. It complements `medical-artifact-transport`: artifact integrity is
verified before the supplied loader sees bytes, and the prior decoded expert is
released before a replacement is loaded. At most one decoded model is resident in
the cache's own state. A consumer can supply memory, scoped file grants or object
streams without native paths in this library.

```python
from medical_expert_paging import Pager

# experts is an immutable tuple of Expert(name, Artifact(...)) descriptors.
with Pager(experts, reader=scoped_reader, load=load_bytes,
           release=release_model, infer=infer_bytes) as pager:
    result = pager.dispatch(registry=experts, chosen=("mycin",), source=b"Patient has fever.")
    print(pager.statistics)
```

All effects are explicit. The reader must be attenuated to the registered parts;
callbacks are not a sandbox. The loader owns partial-load cleanup, and release
must actually relinquish backend model resources. A release failure closes the
cache because physical memory state is unknown. Verified byte buffers also cost
memory. The counters are not whole-process RSS or latency measurements.

Raw outputs are retained without clinical interpretation or source citation
repair. The final application must validate source spans, apply declared expert
scope, retain unfiltered diagnostics and apply identical literal grounding.
There is no training, threshold selection, native backend, file discovery,
retry, network SDK, model promotion or clinical validation. The eight fixtures use
small fake payloads; they do not establish medical accuracy or hardware capacity.

See [the specification](../../../specs/ADJ-MEDICAL-EXPERT-PAGING.md) and #23885 for
its separate router application qualification.
