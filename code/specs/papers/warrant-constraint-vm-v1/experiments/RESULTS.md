# VER39 / Zenodo `v1` End-to-End Empirical Results

- **Measured against commit:** `4326db1feb978b5cb034d4188f37db54acee6be9`
- **Host:** `macOS-26.7.3-arm64-arm-64bit-Mach-O` (`arm64`)

## E1 — Upward Anti-Hyrum's Law Shattering (6 Mandatory + 64 Seeded Random Schedules)

| Caller Subject | Suite Caught? | First Failing Schedule | Mandatory Failed | Random Failed | Total Failed | Run Time (ms) |
|---|---|---|---|---|---|---|
| `compliant_note_index` | `False` | `none (compliant)` | `0/6` | `0/64` | `0/70` | `2.079` |
| `hyrum_readdir_order_caller` | `True` | `mandatory-lex-fifo-v1` | `2/6` | `19/64` | `21/70` | `0.928` |
| `hyrum_unawaited_write_caller` | `True` | `mandatory-insertion-latest-first-v0` | `3/6` | `34/64` | `37/70` | `0.046` |
| `hyrum_fake_byte_offset_caller` | `True` | `mandatory-lex-fifo-v1` | `4/6` | `45/64` | `49/70` | `0.032` |

## E2 — Capability-Projected Partial Interface Views

- **Full `FileSystem` operations:** `6` (`makeDir, readDir, readFile, removeFile, stat, writeFile`)
- **Static `tsc --noEmit` ungranted-call rejections:** `5/5` (`TS2339`)

| Projected View | Exposed Ops | Authority Reduction | Null Prototype | Frozen | Ungranted `undefined` |
|---|---|---|---|---|---|
| `FileSystemReadView` | `readDir, readFile` | `66.7%` | `True` | `True` | `True` |
| `FileSystemWriteSeedView` | `makeDir, writeFile` | `66.7%` | `True` | `True` | `True` |
| `FileSystemSeedView` | `create` | `factory (1/1)` | `True` | `True` | `True` |

## E3 — Downward Conformance & 5-Class CWE Mutant Kill Matrix

| Subject | Target Weakness | Overall Verdict | CWE-22 | CWE-176 | CWE-209 | CWE-400 | CWE-1321 | Time (ms) |
|---|---|---|---|---|---|---|---|---|
| `compliant_memory_fs` | `NONE (sealed baseline)` | **PASS (sealed)** | `PASS` | `PASS` | `PASS` | `PASS` | `PASS` | `19.372` |
| `mutant_m1_proto_store` | `CWE-1321` | **KILLED** | `PASS` | `PASS` | `PASS` | `PASS` | `KILLED` | `23.021` |
| `mutant_m2_dotdot_collapse` | `CWE-22` | **KILLED** | `KILLED` | `PASS` | `PASS` | `PASS` | `PASS` | `14.386` |
| `mutant_m3_error_path_echo` | `CWE-209` | **KILLED** | `KILLED` | `PASS` | `KILLED` | `PASS` | `KILLED` | `9.742` |
| `mutant_m4_naive_overwrite_quota` | `CWE-400` | **KILLED** | `PASS` | `PASS` | `PASS` | `KILLED` | `PASS` | `4.427` |

## E4 — Compositional Certificate Cutoff (`warrant.cert` vs. Full Re-Verification)

- **Full downward TS verification median:** `10.88 ms` (`p99 = 17.261 ms`)
- **`constraint-vm --release` + `drat-check` (3 UNSAT proofs) median:** `20.964 ms`
- **Combined downward verification cost per implementation:** `31.844 ms`
- **Composer `warrant.cert` + `warrant.capabilities` verification median:** **`0.0845 ms`** (`p99 = 1.9572 ms`, certificate size = `2405 bytes`)
- **Empirical per-component verification speedup:** **`376.9x`** (`5/5` tamper controls deterministically rejected)

## E5 — `constraint-vm` Proof Discharge & 5-Language Polyglot CDCL SAT Replay

| Obligation | Expected | CNF Vars | CNF Clauses | `constraint-vm` (ms) | `drat-check` (ms) | DRAT Lemmas | Rust SAT (ms) | TS SAT (ms) | Go SAT (ms) | Python SAT (ms) | Dart SAT (ms) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `qfbv_overwrite_quota_conservation` | `UNSAT` | `1530` | `4170` | `11.723` | `7.215` | `692` | `5.894` | `19.806` | `18.206` | `120.892` | `9.619` |
| `qfbv_rollback_atomicity` | `UNSAT` | `1836` | `4941` | `8.728` | `1.62` | `136` | `2.326` | `6.71` | `21.702` | `74.498` | `5.666` |
| `qfbool_error_code_exclusivity` | `UNSAT` | `15` | `171` | `0.513` | `0.063` | `6` | `0.02` | `0.068` | `0.052` | `0.846` | `0.098` |
| `mutant_m4_naive_overwrite_quota` | `SAT` | `473` | `1276` | `0.363` | `0.0` | `0` | `0.093` | `0.258` | `0.882` | `4.159` | `0.22` |
