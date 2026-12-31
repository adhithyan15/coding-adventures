### Third security review: the two byte ledgers under-counted (before first push)

(The section below, "round 3", is the rework that answered the second
review; this one answers the third.)  One MEDIUM, CWE-400: both ledgers
charged less than was really used, and nothing had measured them together.

- **Storage ledger, 11 to 16% under.**  The prices were payload sizes: a
  one-byte name was charged 16 bytes and a connection an average map entry.
  Really, every separate heap block is at least 32 bytes and an instance's
  `connections` map is at least a four-bucket, 320-byte table.  199 650
  one-port instances used 1.12 times their charge, 205 200 `CONST_0` cells
  on one net 1.16 times.  `builder::cost` is now an allocation model:
  `chunk` (heap block), `table` (hash table at its real size), `grown`
  (growing table at its worst moment), record sizes from `size_of`, and
  three figures per stored thing (netlist, builder, `validate()`) compared
  as `netlist + max(build, check)`.  The counter entries behind generated
  names (`{hint}_{n}`, clashing cell names) are charged too.  The vectors of
  the emitted module are reserved at their exact size (the instance vector
  used to be grown by doubling: 180 000 slots for 90 001 instances).
  After: the same fillers are at 0.77 and 0.79 of their charge, and the
  densest shapes found (ten 101-byte pin names per instance; 100-byte wire
  and cell names) at 0.97 and 0.93, whole process against bytes charged.
- **Flat ledger, 21% under for colliding names.**  Each flattened name that
  collides costs the format one more name-set entry and one more copy of
  the name; the builder did not model collisions and relied on slack.  The
  flat figure is now the larger of two estimates: the format's charge with
  **every** prefixed name assumed to collide, and a model of what
  `flatten()` really allocates (result vectors, name tables, clash
  counters, scopes).  `gate-netlist-format` is not changed.
- **The two ledgers add up.**  Reviewer's combined shape (storage filled
  with one-port instances, flat ledger with colliding leaves under towers
  of long names), release, whole process:

  | limits | before | after |
  |---|---|---|
  | default: `inst1 199030 clashdeep 246` | accepted, 0.48 s, 259 200 KiB | refused `TooMuchStorage` at instance 132 535, 0.12 s, 88 436 KiB |
  | every ceiling: `inst1 284500 clashdeep 258` | accepted, 0.57 s, 317 696 KiB | refused `TooMuchStorage` at instance 142 003, 0.12 s, 95 120 KiB |
  | `inst1 199650` alone, real / charged | 1.116 | 0.753 (refused at 132 535) |
  | `constsame 205200` alone, real / charged | 1.156 | 0.772 (refused at 134 979) |

  The worst combination the builder now **accepts**, with both ledgers on
  their accept boundary (`worst_case combined_worst`): 0.66 s, 214 184 KiB
  (209 MiB) at the defaults; 0.56 s, 228 640 KiB (223 MiB) with every limit
  at its ceiling.  `hostile_release` binds the defaults at 230 MiB and the
  ceilings at 256 MiB, and asserts that one more filler instance or one
  more colliding pair is refused.
- INFO: the README called cells, bits and steps "exact"; they are upper
  bounds (`drive_output` charges a `BUF` and five steps even if a rename is
  emitted; the top module's ports count as flat bits).  Wording corrected.
- INFO: names in error text were shown with `{:?}`, which leaves invisible
  "printable" characters (U+3164, U+115F, U+2800) unescaped.  Names now go
  through the same printable-ASCII filter as labels.
- INFO: a failed builder still copied caller input (`kind.to_lowercase()`
  before the check in `cell`, `xs.to_vec()` in the reductions).  The failed
  flag is now tested first.
- `cost::chunk`, `cost::table` and `cost::grown` saturate on absurd
  arguments instead of overflowing (found by the new test while writing
  it).

#### API changes in this round

- `Limits::DEFAULT.max_flat_bytes`: 100 MiB -> **120 MiB**, and the figure
  compared with it changed meaning (larger of the format's charge with
  collisions assumed, and the real-allocation estimate).  Hierarchical
  designs are charged up to about twice what they were; flat ones about
  12% more.
- `HARD_MAX_STORED_BYTES`: 160 MiB -> **120 MiB**.
  `Limits::DEFAULT.max_stored_bytes` stays 112 MiB, but everything is
  priced higher, so less fits: the largest single instance is 130 371
  ports (150 000 used to fit), the largest flat MUX2 chain 70 031 cells
  (was 70 849), 300 instances fed by 4 096 one-bit nets are refused with
  `TooMuchStorage` (was `TooManyCells`).
- `builder::cost`: **removed** `PORT`, `BUILD_NET`, `BUILD_ITEM`,
  `PIN_BIT`; **added** `fn chunk`, `fn table`, `fn grown`, `fn check_net`,
  `NET_REC`, `PORT_REC`, `INST_REC`, `CONN_SLOT`, `CHECK_NET`, `CHECK_BIT`,
  `CHECK_PIN`, `CHECK_RECORD`, `DRIVE`, `CLASH_SUFFIX`; `MODULE`, `NET`,
  `SET_SLOT`, `INST`, `CONN`, `BIT`, `ENTRY`, `COUNTER_DIGITS` are
  unchanged.
- `Usage`: new field `netlist_bytes` (code that builds or destructures a
  `Usage` literally must add it).  `stored_bytes` and `flat_bytes` are
  larger for the same design.
- `BuildError` is unchanged.  Its `Display` output is unchanged for ASCII
  names; non-ASCII characters in names now appear as `\u{..}`.
- `cell()` with an unknown kind returns the placeholder without creating a
  wire first; `cell`, `and_n`, `or_n`, `xor_n` on a failed builder return
  the placeholder (they already produced nothing usable).
- `examples/worst_case`: shape `ports_150k_instance` is renamed
  `ports_max_instance`; new shapes `combined_worst`,
  `combined_worst_raised`, `review3_combined`, `review3_combined_raised`,
  `fill_one_port`, `fill_long_ports`, `fill_long_names`,
  `fill_tiny_modules`, `fill_const_same`; every line now ends with
  `stored=<bytes>`.

