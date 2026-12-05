# Changelog

## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).
- Lower JFET `B` into the Parker-Skellern doping-tail field instead of treating
  it as a beta alias, while retaining `BETA` and `BET` transconductance inputs.
- Give canonical MOS Level-1 `CBD` precedence over the `CJD` alias.
- Give canonical MOS Level-1 `CBS` precedence over the `CJS` alias.
- Give canonical MOS Level-1 `N_SUB` precedence over the `NSUB` and `N` aliases.
- Give canonical MOS Level-1 `VT0` precedence over the `VTO` and `VTH` aliases.
- Give canonical MOS Level-1 `U0` precedence over the `UO` alias.
- Give canonical MOS Level-1 `LAMBDA` precedence over the `LAM` alias.
- Give canonical MOS Level-1 `T_NOM` precedence over the `TNOM` alias.
- Give canonical BJT and JFET `TNOM` precedence over the `T_NOM` alias.
- Validate finite JFET `LAMBDA` and `LAM` model-card values.
- Validate finite JFET `VTO`, `VT0`, and `VTH` model-card values.
- Validate positive, finite JFET `BETA` and `BET` model-card values.
- Lower the JFET `LAM` alias with canonical `LAMBDA` precedence.
- Lower the JFET `VT0` and `VTH` threshold aliases with canonical `VTO` precedence.
- Lower the JFET `BET` transconductance alias with canonical `BETA` precedence.
- Normalize hyphens in supported model-card parameter aliases.
- Normalize hyphen and underscore separators in supported model type aliases.
- Normalize the `PCH` model type alias to canonical `PMOS` cards.
- Normalize the `NCH` model type alias to canonical `NMOS` cards.
- Normalize the `PJ` model type alias to canonical `PJF` cards.
- Normalize the `PJFET` model type alias to canonical `PJF` cards.
- Normalize the `NJ` model type alias to canonical `NJF` cards.
- Normalize the `NJFET` model type alias to canonical `NJF` cards.
- Normalize the `DIODE` model type alias to canonical `D` cards.
- Validate finite, non-negative MOS Level-1 model-card `CGBO` values.
- Validate finite, non-negative MOS Level-1 model-card `CGDO` values.
- Validate finite, non-negative MOS Level-1 model-card `CGSO` values.
- Validate and lower BJT model-card `XCJC` base-collector capacitance fraction.
- Validate and lower BJT model-card `IRB` base-resistance half-current.
- Validate and lower optional BJT model-card `RBM` minimum base resistance.
- Validate and lower BJT model-card `RB` base resistance.
- Validate and lower BJT model-card `RC` collector resistance.
- Validate and lower BJT model-card `RE` emitter resistance.
- Validate and lower BJT model-card `VTF` forward transit-time voltage scale.
- Validate and lower BJT model-card `ITF` forward transit-time current.
- Validate and lower BJT model-card `XTF` forward transit-time bias
  coefficient.
- Validate and lower BJT model-card `PTF` forward excess phase.
- Validate and lower BJT model-card `AF` flicker-noise exponent.
- Validate and lower BJT model-card `KF` flicker-noise coefficient.
- Validate and lower BJT model-card `TNOM` / `T_NOM` nominal temperature.
- Validate and lower BJT model-card `IKR` reverse beta roll-off current.
- Validate and lower BJT model-card `BR` / `BETA_R` reverse beta.
- Validate and lower BJT model-card `XTB` forward-beta temperature exponent.
- Validate and lower BJT model-card `NC` base-collector leakage emission
  coefficient.
- Validate and lower BJT model-card `ISC` base-collector leakage saturation
  current with `C4 * IS` fallback semantics.
- Validate and lower BJT model-card `NE` base-emitter leakage emission
  coefficient.
- Validate and lower BJT model-card `ISE` base-emitter leakage saturation
  current with `C2 * IS` fallback semantics.
- Validate and lower BJT model-card `IKF` / `IK` forward beta roll-off
  current.
- Validate and lower BJT model-card `FC` forward-bias depletion coefficient.
- Validate and lower BJT model-card `MJC` / `MC` base-collector grading
  coefficient.
- Validate and lower BJT model-card `VJC` / `PC` base-collector junction
  potential.
- Validate and lower BJT model-card `MJE` / `ME` base-emitter grading
  coefficient.
- Validate and lower BJT model-card `VJE` / `PE` base-emitter junction
  potential.
- Validate and lower BJT model-card `NR` reverse emission coefficient.
- Validate and lower BJT model-card `NF` forward emission coefficient.
- Validate and lower BJT model-card `VAR` / `VB` reverse Early voltage.
- Validate and lower BJT model-card `VAF` / `VA` forward Early voltage.
- Validate and lower BJT model-card `EG` energy gap.
- Validate and lower BJT model-card `XTI` temperature exponent.
- Validate and lower JFET model-card `BETATCE` alternative mobility temperature
  coefficient while preserving omission for `BEX` fallback.
- Validate and lower JFET model-card `BEX` mobility temperature exponent.
- Validate and lower JFET model-card `TNOM` / `T_NOM` nominal temperature.
- Validate and lower JFET model-card `VTOTC` alternative threshold-voltage
  temperature coefficient.
- Validate and lower JFET model-card `TCV` threshold-voltage temperature
  coefficient.
- Validate and lower JFET model-card `RS` source resistance.
- Validate and lower JFET model-card `RD` drain resistance.
- Validate and lower JFET model-card `GDSNOI` channel-noise coefficient.
- Validate and lower JFET model-card `NLEV` noise equation level.
- Validate and lower JFET model-card `EG` energy gap.
- Validate and lower JFET model-card `XTI` temperature exponent.
- Validate and lower JFET model-card `IS` gate saturation current.
- Validate and lower JFET model-card `FC` depletion coefficient.
- Validate and lower JFET model-card `PB` / `VJ` junction potential.
- Validate and lower JFET model-card `AF` flicker-noise exponent.
- Validate and lower JFET model-card `KF` flicker-noise coefficient.
- Validate and lower diode model-card `AF` flicker-noise exponent.
- Validate and lower diode model-card `KF` flicker-noise coefficient.
- Validate and lower diode model-card `EG` energy gap.
- Validate and lower diode model-card `XTI` temperature exponent.
- Validate and lower diode model-card `FC` depletion coefficient.
- Validate and lower diode model-card `M` / `MJ` grading coefficient.
- Validate and lower diode model-card `VJ` / `PB` junction potential.
- Validate and lower finite, non-negative diode model-card `RS` series resistance.
- Validate positive finite diode model-card `IBV` breakdown current.
- Validate positive finite diode model-card `BV` breakdown voltage.
- Validate positive finite diode model-card `N` emission coefficient.
- Validate finite, non-negative diode model-card `TT` transit time.
- Validate positive finite BJT model-card `IS` saturation current.
- Validate finite, non-negative BJT model-card `TF` and `TR` transit times.
- Validate BJT model-card `CJC` / `CJC0` / `CBC` base-collector capacitance and
  lower the `CJC0` alias instead of silently dropping it.
- Validate BJT model-card `CJE` / `CJE0` / `CBE` base-emitter capacitance and
  lower the `CJE0` alias instead of silently dropping it.
- Validate BJT model-card `VT` / `V_T` thermal voltage and lower the `V_T`
  alias instead of silently dropping it.
- Validate and lower the BJT model-card `HFE` forward-beta alias.
- Validate BJT model-card `BF` / `BETA` / `BETA_F` forward beta and lower the
  `BETA` alias instead of silently dropping it.
- Validate diode model-card `CJO` / `CJ` / `CJ0` junction capacitance and
  lower the `CJ` alias instead of silently dropping it.
- Validate diode model-card `VT` / `V_T` thermal voltage and lower the `V_T`
  alias instead of silently dropping it.
- Validate diode model-card `IS` / `JS` saturation current and lower the `JS`
  alias instead of silently dropping it.
- Validate and lower JFET model-card `CGD` and `CGD0` gate-drain capacitance
  parameters instead of silently dropping them.
- Validate and lower JFET model-card `CGS` and `CGS0` gate-source capacitance
  parameters instead of silently dropping them.
- Validate MOS model-card `NSS` and `TPG` process parameters and derive missing
  `VT0`, `GAMMA`, and `PHI` values from `N_SUB` / `TOX` through shared engine semantics.
- Validate and lower MOS model-card `CJS` and `CJD` aliases as canonical `CBS`
  and `CBD` junction capacitances.
- Reject negative and non-finite MOS model-card `AF` values before lowering
  valid flicker-noise exponents.
- Reject negative and non-finite MOS model-card `KF` values before lowering
  valid flicker-noise coefficients.
- Reject MOS model-card `FC` values outside `[0, 1)` or non-finite values
  before lowering valid forward-bias depletion coefficients.
- Reject negative and non-finite MOS model-card `MJSW` values before lowering
  valid sidewall-junction grading coefficients.
- Reject negative and non-finite MOS model-card `MJ` values before lowering
  valid bottom-junction grading coefficients.
- Reject zero, negative, and non-finite MOS model-card `PB` values before
  lowering valid bulk-junction potentials.
- Reject negative and non-finite MOS model-card `JS` values before lowering
  valid junction saturation-current densities.
- Reject negative and non-finite MOS model-card `CJSW` values before lowering
  valid sidewall-junction capacitance densities.
- Reject negative and non-finite MOS model-card `CJ` values before lowering
  valid bottom-junction capacitance densities.
- Reject negative and non-finite MOS instance `PS` values before lowering
  valid source diffusion perimeters.
- Reject negative and non-finite MOS instance `PD` values before lowering
  valid drain diffusion perimeters.
- Reject negative and non-finite MOS instance `AS` values before lowering
  valid source diffusion areas.
- Reject negative and non-finite MOS instance `AD` values before lowering
  valid drain diffusion areas.
- Reject negative and non-finite MOS instance `NRS` values before lowering
  valid source diffusion square counts.
- Reject negative and non-finite MOS instance `NRD` values before lowering
  valid drain diffusion square counts.
- Reject MOS model-card `LD` values that are non-finite, negative, or leave a
  non-positive effective Level-1 channel length.
- Reject negative and non-finite MOS model-card `RSH` values before lowering
  Level-1 sheet resistance.
- Reject negative and non-finite MOS model-card `RS` values before lowering
  Level-1 source resistance.
- Reject negative and non-finite MOS model-card `RD` values before lowering
  Level-1 drain resistance.
- Reject zero, negative, and non-finite MOS model-card `TNOM` / `T_NOM` values
  before lowering Level-1 nominal temperature.
- Reject zero, negative, and non-finite MOS model-card `IS` values before
  lowering Level-1 saturation current.
- Reject zero, negative, and non-finite MOS model-card `L` values before
  lowering Level-1 default length.
- Reject zero, negative, and non-finite MOS model-card `W` values before
  lowering Level-1 default width.
- Reject zero, negative, and non-finite MOS model-card `PHI` values before
  lowering Level-1 surface potential.
- Reject negative and non-finite MOS model-card `GAMMA` values before lowering
  Level-1 body effect.
- Reject non-finite MOS model-card `LAMBDA` / `LAM` values and lower the `LAM`
  alias into Level-1 channel-length modulation.
- Reject non-finite MOS model-card `VT0` / `VTO` / `VTH` values and lower the
  `VTH` alias into Level-1 threshold voltage.
- Reject zero, negative, and non-finite explicit MOS model-card `KP` values.
- Lower and validate MOS model-card `U0` / `UO`, deriving `KP` from surface
  mobility and `TOX` when no explicit transconductance is supplied.
- Validate and lower MOS model-card `TOX` into Level-1 oxide thickness instead
  of silently discarding it.
- Reject non-finite and non-Level-1 MOS model-card `LEVEL` values while
  preserving explicit and implicit Level 1 cards.
- Parse `.save`, scoped or global `.probe`, and `.measure` / `.meas` cards,
  and expose `select_outputs()` / `measure_results()` helpers plus matching
  `ParsedNetlist` methods for analysis-plan results.
- Add a deck execution layer with `build_analysis_plan()`, `run_analysis_plan()`,
  `run_netlist()`, plus matching `ParsedNetlist` methods for runnable `.op`,
  `.dc`, `.ac dec` / `.ac log`, and `.tran` cards.

## 0.3.0 — 2026-06-05

- Resolve `.temp` cards into Kelvin engine-call temperatures and let explicit
  `.noise temp=<kelvin>` overrides win over deck-level operating temperatures.
- Route selected `.options` keys into engine-call helpers:
  `dc_op_kwargs()` for DC Newton options and `transient_kwargs()` for
  transient method/adaptive-step options.
- Parse SPICE `.four <frequency> <V(node)|I(source)>...` Fourier-analysis
  cards.
- Parse SPICE `.print <analysis> <V(node)|I(source)>...` and
  `.plot <analysis> <V(node)|I(source)>...` output cards.
- Parse SPICE `.temp <celsius> [celsius ...]` operating-temperature cards.
- Parse MOS Level-1 capacitance parameters with `.model ... NMOS|PMOS(... CGSO=<c>
  CGDO=<c> CGBO=<c> CBS=<c> CBD=<c>)`.
- Parse diode model-card emission coefficients with `.model ... D(... N=<n>)`
  and pass them into Python `Diode` elements.
- Parse diode model-card reverse-breakdown parameters with
  `.model ... D(... BV=<v> IBV=<i>)`.
- Parse diode model-card junction capacitance with
  `.model ... D(... CJO=<c>)` / `.model ... D(... CJ0=<c>)`.
- Parse diode model-card transit time with `.model ... D(... TT=<time>)`.
- Parse BJT model-card capacitances with `.model ... NPN|PNP(... CJE=<c>
  CJC=<c>)` and pass them into Python `BJT` elements.
- Parse BJT model-card forward transit time with
  `.model ... NPN|PNP(... TF=<time>)`.
- Parse BJT model-card reverse transit time with
  `.model ... NPN|PNP(... TR=<time>)`.
- Parse and validate transient integration methods from
  `.tran ... method=<euler|trap|gear2>`, and expose fallback routing from
  `.options method=<...>`.
- Parse conservative SPICE `T` transmission-line cards of the form
  `Tname n1 n2 n3 n4 Z0=<ohms> TD=<seconds>`, including subcircuit node
  remapping and validation for unsupported, missing, non-finite, and
  non-positive parameters.
- Reject SPICE `K` mutual-inductor cards that reference missing inductors or
  use non-finite coupling coefficients.
- Parse SPICE `K` mutual-inductor cards into `MutualInductor` elements,
  including subcircuit-local inductor reference remapping.

## 0.2.0 — 2026-05-16

- Parse SPICE `J` JFET elements via `.model <name> NJF(...)` and
  `.model <name> PJF(...)` cards with `BETA` / `B`, `VTO`, and `LAMBDA`
  parameters, including subcircuit drain/gate/source remapping.
- Parse capacitor `IC=<voltage>` initial-voltage parameters.
- Parse inductor `IC=<current>` initial-current parameters.
- Parse SPICE independent source `AC <magnitude> [phase]` specifications for
  voltage and current sources, including `DC <value> AC ...` mixed bias/input
  forms.
- Parse SPICE `.tf V(output_node) input_source` transfer-function analysis
  cards.
- Parse SPICE `.sens V(output_node)` DC sensitivity analysis cards.
- Parse SPICE `.mc V(output_node) n_trials [tolerance] [distribution] [seed]`
  Monte Carlo DC analysis cards.
- Parse SPICE `.noise V(output_node) input_source [freq ...] [temp=<kelvin>]`
  AC noise analysis cards.
- Parse SPICE `.options key=value ...` simulator-options cards.

## 0.1.6

- Parse `.model <name> NMOS(...)` and `.model <name> PMOS(...)` cards into
  `mosfet_models.MOSFET` Level-1 wrappers.
- Parse `M` MOSFET elements into `spice_engine.Mosfet` instances, including
  per-instance Level-1 parameter overrides such as `W=...` and `L=...`.
- Remap MOSFET drain/gate/source/body terminals during `.subckt` expansion.

## 0.1.5

- Parse `.model <name> NPN(...)` and `.model <name> PNP(...)` cards into
  `ModelCard` records.
- Parse `Q` BJT elements into `spice_engine.BJT` instances using `IS`,
  `BF`/`BETA_F`, and `VT` model parameters.
- Remap BJT collector/base/emitter terminals during `.subckt` expansion.

## 0.1.4

- Parse `.model <name> D(...)` cards into `ModelCard` records.
- Parse `D` diode elements into `spice_engine.Diode` instances using `IS` and
  `VT` model parameters.
- Remap diode terminals during `.subckt` expansion.

## 0.1.3

- Add SPICE `H` / CCVS controlled-source parsing, including subcircuit output
  node remapping and local controlling source-name remapping.

## 0.1.2

- Add SPICE `F` / CCCS controlled-source parsing, including subcircuit output
  node remapping and local controlling source-name remapping.

## 0.1.1

- Add SPICE `E` / VCVS controlled-source parsing, including subcircuit node
  remapping for expanded VCVS elements.

## 0.1.0

- Add a first SPICE3 netlist parser slice for linear R/C/L circuits,
  independent V/I sources, VCCS elements, PWL/PULSE/SIN/EXP source waveforms,
  and `.op`, `.tran`, `.dc`, and `.ac` analysis cards.
- Add first `.subckt` / `X` instance expansion for hierarchical netlists made
  from supported primitive elements.
