- The broker runs confined (D18S P2.6d-3): `launch` starts it through
  `chief-of-staff-linux-sandbox` under `broker_plan()`, a plan with no
  capabilities, instead of spawn-isolation's `isolate_and_exec`.
