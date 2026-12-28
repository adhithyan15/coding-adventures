## Agent outcomes, grants and vectors (UI96 brick 8)

- `act` steps may say how they end (`outcome`, `done` by default); ending otherwise is `Fail(Outcome)`.
- New `remove` step, optional `grant` and `expect.snapshot`. `schema` stays 1.
- Breaking for drivers: `Driver::start` takes the vector's grant, `Progress::Done` carries a `StepOutcome`, `Observation` has `snapshot`.
- Eight agent vectors (`corpus::AGENT`), three of them agent-only with a listed reason. The two pressing `HostButton` vectors state `maxRisk: irreversible`; the disabled one now expects `refused-disabled`.
