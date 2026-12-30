# MX03 Metal isolated graph execution

An application with a selected `MetalExecutor` can execute a bounded MatrixIR
graph against that Metal device and receive owned output bytes. This is an
in-process entry point. Inputs and outputs follow their MatrixIR declaration
order. A named inference manifest can use its existing positional bindings
without translating the graph or its values.

## Admission and completion

The entry point accepts F32 graphs within the existing Metal rank and
dimension limits, at most 4,096 declarations or operations per table, and
at most 16 MiB per tensor. Initial input and literal storage, all allocation
steps, and staged output bytes together may occupy at most 64 MiB.
Public declarations must resolve to the tensor table with matching metadata
and unambiguous producers. Every input must have its exact logical size.
Existing MatrixIR validation checks operator semantics. The existing
runtime planner selects only the Metal profile. Unsupported operation forms
such as a reduction over multiple axes fail before inputs are uploaded.

The execution creates a private buffer store and retains the existing
device, queue, pipelines, planner, command completion, and retirement
rules. Existing planner transfers from host residency remain local copies
within that private namespace. The public raw request store cannot access
the run's allocations, even when both use the same numeric buffer ID.
The call returns owned output bytes and the number of successful native
command submissions after ordered GPU completion and all readbacks.
An admission, allocation, encoding, completion, or readback failure
returns an error without publishing any output bytes. The private store
releases its references on every exit.

## Immutable literal writes

An exactly sized materialized literal can populate its own dedicated
allocation without completing previously recorded GPU work. The fast path
requires an unused allocation generation from the current isolated run.
Any prior read, compute write, transfer, literal write, or retirement
invalidates that allocation's eligibility. A fresh allocation made after
retirement is a distinct native resource even when its numeric ID is reused.
An encoder referencing the old allocation retains the old resource until
completion under the existing batch retirement limits.

All other host access and ordinary raw `Dispatch` retain their existing
fences and failure visibility. No new wire messages, backend profile, or
device fallback are introduced.
