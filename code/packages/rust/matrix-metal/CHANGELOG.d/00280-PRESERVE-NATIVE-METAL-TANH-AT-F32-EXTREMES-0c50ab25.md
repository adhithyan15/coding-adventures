## Preserve native Metal Tanh at F32 extremes

- Preserve signed zeros and subnormal inputs and saturate large states to the nearest unit value.
- Use precise Metal tanh between the exact intervals and compare native readbacks to an independent reference.
