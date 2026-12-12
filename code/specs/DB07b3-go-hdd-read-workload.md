# DB07b3 — Compare HDD read schedules on the same queued workload

Submit an entire bounded batch at tick zero and service one read at
a time on the timed HDD. Report the exact order and wait, service
and finish ticks so the two policies can be compared on the same
input.
[HDD dispatch policy](DB07b1-go-hdd-dispatch-selection.md) · [Selected request dispatch](DB07b2-go-selective-io-dispatch.md)

Add Go `hdd-read-workload`.

```go
type Request struct {
    ID    uint64
    Block int64
}
type Service struct {
    Request Request
    Wait    uint64
    Timing  hddseektiming.Result
}
type Report struct {
    Serviced []Service
    Final    hddseektiming.State
}
type RequestError struct {
    Index int
    Cause error
}

func Run(geometry hddgeometry.Geometry, policy hdddispatchselection.Policy, requests []Request) (Report, error)
```

Check policy, workload length and geometry in that order. Preserve
`hdddispatchselection.ErrPolicy` for an unknown policy. Accept zero
through `storageioqueuestate.MaxDepth` requests and use
`ErrWorkloadSize` over the limit. An accepted empty workload returns
a zero report. In arrival order, admit each ID through the queue and
check its block with the geometry. Wrap the first request refusal
with `*RequestError`, its zero-based input index and exact unwrapped
cause. Return a zero report
on any preflight refusal and preserve the input slice.

Create an empty timed HDD with its head at cylinder zero and clock
at tick zero. For each service, read the current position and pass
pending blocks in arrival order to `Choose`. Dispatch its index,
issue the selected physical read and complete that active request.
Save the request, start tick as `Wait`, and the read's applied
timing. Update `Final` to the actual end position. An operation
that fails after preflight returns only the completed service prefix
and its position, along with the first exact cause. An output slice
is owned by the caller.

Compare complete traces with an independent seek and rotation
model. Cover sequential and random batches, stable ties, duplicate
blocks with distinct IDs, late clock overflow and identical input
replay under both policies. Check that lower applied timings match
the selector and preserve request IDs even when two blocks coincide.
Run both build lists, race, vet, tidy, 386, guided inputs and named
controls for dispatching index zero under both policies or using
seek alone to compare service time. Arrival times during service and
starvation under sustained arrivals are separate follow-up work.

For two cylinders, two surfaces and three sectors per track, submit
blocks 11, 0, 4 and 5 at tick zero. Both policies use the same media
timing. FIFO takes the trip to cylinder one first and then returns to
cylinder zero. Shortest service reads the three blocks at cylinder
zero while their sectors are immediately available.

| Policy | Service order | Wait ticks in service order | Final tick |
|---|---|---|---:|
| FIFO | 11, 0, 4, 5 | 0, 6, 10, 11 | 12 |
| Shortest service | 0, 4, 5, 11 | 0, 1, 2, 3 | 9 |
