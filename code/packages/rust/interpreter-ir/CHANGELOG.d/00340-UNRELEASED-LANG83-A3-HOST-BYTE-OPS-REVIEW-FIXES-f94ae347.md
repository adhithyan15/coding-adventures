## Unreleased — LANG83 A3 — host byte ops: review fixes

A static engine now decides writes by an allow-list (`INTEGER_TYPES`): `unproven_static_writes` reports every `host_write_byte` whose value is neither provably an integer nor provably not one (`any`, a reference, an unknown hint, mixed definitions), as `HostOpFault::UnprovenWrite`. Before, such values were written as raw bits. `host_op_errors` also refuses a module that mixes the host ops with an old I/O builtin or op (`HostOpFault::MixedWithBuiltinIo`).

