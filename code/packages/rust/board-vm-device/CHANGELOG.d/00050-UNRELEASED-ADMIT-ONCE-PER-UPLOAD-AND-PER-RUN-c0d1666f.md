## Unreleased — Admit once per upload and per RUN

- Every background slice used to repeat admission, and the runtime then validated the same module again, so one upload could make each slice arbitrarily expensive (denial of service).
- Admission now runs at PROGRAM_END, STORE_PROGRAM and RUN. A background run records the HAL capabilities it was admitted against, and a slice admits again when there is no record or the capabilities differ. A refused module still never executes.
- A foreground RUN likewise validates once instead of twice.
- PROGRAM_CHUNK and PROGRAM_END drop any background run, so no run can outlive the bytes it was admitted for. PROGRAM_BEGIN already stopped it.
