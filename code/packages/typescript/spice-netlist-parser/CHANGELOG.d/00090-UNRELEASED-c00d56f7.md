## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- Fix the CLI on Windows: `dist/cli.js` decided whether it was the entry point
  by comparing `import.meta.url` with a hand-built `file://${argv[1]}` string,
  which never matches a Windows path, so `main()` never ran and every command
  printed nothing with exit status 0. It now compares against
  `pathToFileURL(argv[1]).href`. Found by `tests/cli-contract.test.ts` on
  `build (windows-2025)` in #17972.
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
- Reject negative and non-finite MOS model-card `AF` values and lower valid
  flicker-noise exponents instead of silently dropping them.
- Reject negative and non-finite MOS model-card `KF` values and lower valid
  flicker-noise coefficients instead of silently dropping them.
- Reject MOS model-card `FC` values outside `[0, 1)` or non-finite values and
  lower valid forward-bias depletion coefficients instead of silently dropping them.
- Reject negative and non-finite MOS model-card `MJSW` values and lower valid
  sidewall-junction grading coefficients instead of silently dropping them.
- Reject negative and non-finite MOS model-card `MJ` values and lower valid
  bottom-junction grading coefficients instead of silently dropping them.
- Reject zero, negative, and non-finite MOS model-card `PB` values and lower
  valid bulk-junction potentials instead of silently dropping them.
- Reject negative and non-finite MOS model-card `JS` values and lower valid
  junction saturation-current densities instead of silently dropping them.
- Reject negative and non-finite MOS model-card `CJSW` values and lower valid
  sidewall-junction capacitance densities instead of silently dropping them.
- Reject negative and non-finite MOS model-card `CJ` values and lower valid
  bottom-junction capacitance densities instead of silently dropping them.
- Reject negative and non-finite MOS instance `PS` values and lower valid
  source diffusion perimeters instead of silently dropping them.
- Reject negative and non-finite MOS instance `PD` values and lower valid
  drain diffusion perimeters instead of silently dropping them.
- Reject negative and non-finite MOS instance `AS` values and lower valid
  source diffusion areas instead of silently dropping them.
- Reject negative and non-finite MOS instance `AD` values and lower valid
  drain diffusion areas instead of silently dropping them.
- Reject negative and non-finite MOS instance `NRS` values and lower valid
  source diffusion square counts instead of silently dropping them.
- Reject negative and non-finite MOS instance `NRD` values and lower valid
  drain diffusion square counts instead of silently dropping them.
- Reject MOS model-card `LD` values that are non-finite, negative, or leave a
  non-positive effective Level-1 channel length, and lower valid values.
- Reject negative and non-finite MOS model-card `RSH` values and lower valid
  Level-1 sheet resistance instead of silently dropping it.
- Reject negative and non-finite MOS model-card `RS` values and lower valid
  Level-1 source resistance instead of silently dropping it.
- Reject negative and non-finite MOS model-card `RD` values and lower valid
  Level-1 drain resistance instead of silently dropping it.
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
  and expose `selectOutputs()` / `measureResults()` helpers plus matching
  `ParsedNetlist` methods for analysis-plan results.
- Add a deck execution layer with `buildAnalysisPlan()`, `runAnalysisPlan()`,
  `runNetlist()`, plus matching `ParsedNetlist` methods for runnable `.op`,
  `.dc`, `.ac dec` / `.ac log`, and `.tran` cards.

