---
category: Testing & coverage
---

# Validate every sensor row cell before selecting features

The baseline used seven indoor temperatures from a nine-temperature row. Its
anchor validator checked only those seven values and T4, then returned the
selected values for prediction. A bypassed parent record with invalid T6 or
malformed humidity cells therefore passed even though the API accepted a full
`SensorRow`.

Validate the complete typed row, including all tuple lengths, numeric types,
finite values, and declared units. After that boundary check, build a separate
projection containing only channels the predictor is allowed to read. A
valid-but-unused channel must pass validation and leave predictions unchanged.
