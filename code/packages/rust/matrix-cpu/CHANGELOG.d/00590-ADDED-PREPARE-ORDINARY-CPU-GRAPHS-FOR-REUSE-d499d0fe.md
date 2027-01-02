### Added — prepare ordinary CPU graphs for reuse

Prepare a CPU placement once with an explicit reservation-byte cap. Each
run uses a fresh executor and checks allocated IDs, response echoes and
output lengths before returning ordered bytes.
