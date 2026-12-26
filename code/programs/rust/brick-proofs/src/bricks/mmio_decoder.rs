//! # The brick `mmio-decoder` (ING05 4.1, slice B5)
//!
//! ```text
//!   real  addr_w=16, 5 ranges   ROM 0000+8000, RAM 8000+2000, three devices at F000, F008, F010
//!   twin  addr_w=4, 3 ranges    0+8, 8+4, 14+2 (12 and 13 are a hole)
//! ```
//!
//! The table is a parameter.  Its digest is in the params (`table=sha256:...`) and in the module
//! name.  A digest cannot be inverted, so this program builds only the tables written here.
//!
//! **Three claims over one netlist** (ING05 4.1), each with a `miter` row (SAT and DRAT,
//! `checked`) and an `exhaustive` row (every address, `en` both ways, against the sorted-interval
//! lookup too):
//!
//! | claim | rows | property |
//! |---|---|---|
//! | `<id>` | `miter`, `exhaustive` | total and exact: `sel[i]` is high exactly for range `i` |
//! | `<id>/disjoint` | the same | at most one `sel` is high |
//! | `<id>/hit` | the same | `hit == OR(sel)` |

use crate::kit::{claim_id, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_models::models::mmio_decoder::{
    native, DecodeModel, DecodeTable, Fault, Property, FILES,
};
use hnl_bricks_bus::{addr_decoder_module, DecodeEntry, DecoderCfg, DecoderKind};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "mmio-decoder";

/// `(base, size, select)` records.
type Records = &'static [(u64, u64, u64)];

/// The registered parameter sets: `(addr_w, records, role)`.  The `select` numbers are not in
/// address order, so a decoder that numbered its lines by position would be rejected.
const SETS: [(usize, Records, Role); 2] = [
    (
        16,
        &[
            (0x0, 0x8000, 0),
            (0x8000, 0x2000, 1),
            (0xF000, 0x8, 2),
            (0xF008, 0x8, 4),
            (0xF010, 0x4, 3),
        ],
        Role::Real,
    ),
    (
        4,
        &[(0x0, 0x8, 0), (0x8, 0x4, 2), (0xE, 0x2, 1)],
        Role::Twin,
    ),
];

/// The three claims: the id suffix and the property the model is built around.
const CLAIMS: [(&str, Property); 3] = [
    ("", Property::Exact),
    ("/disjoint", Property::AtMostOne),
    ("/hit", Property::HitIsOr),
];

/// The model sabotages.
const FAULTS: [(&str, Fault); 4] = [
    ("range-end-off-by-one", Fault::RangeEndOffByOne),
    ("enable-ignored", Fault::EnableIgnored),
    ("hit-from-wrong-subset", Fault::HitFromWrongSubset),
    ("shared-decode", Fault::SharedDecode),
];

/// The builder's configuration of a table.
pub fn cfg(addr_w: usize, records: &[(u64, u64, u64)]) -> DecoderCfg {
    DecoderCfg {
        kind: DecoderKind::Mmio,
        addr_w,
        table: records
            .iter()
            .map(|&(base, size, select)| DecodeEntry { base, size, select })
            .collect(),
    }
}

/// The canonical params (empty if `brick-kit` refuses the table, which a test forbids).
pub fn params_of(addr_w: usize, records: &[(u64, u64, u64)]) -> String {
    let rows: Vec<brick_kit::blob::TableRecord> = records
        .iter()
        .map(|&(base, size, select)| brick_kit::blob::TableRecord { base, size, select })
        .collect();
    let Ok(blob) = brick_kit::blob::table(&rows) else {
        return String::new();
    };
    brick_kit::Params::new()
        .int("addr_w", addr_w as u64)
        .blob("table", &blob)
        .canonical()
        .unwrap_or_default()
}

/// The registered set whose canonical params are exactly `params`, or a refusal.
fn parse(params: &str) -> Result<(usize, Records), String> {
    SETS.iter()
        .find(|&&(a, t, _)| !params.is_empty() && params_of(a, t) == params)
        .map(|&(a, t, _)| (a, t))
        .ok_or_else(|| "the params are not those of a registered table".to_string())
}

/// The module of the builder as the top of a flat netlist.
fn module_as_top(addr_w: usize, records: Records) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = addr_decoder_module(&mut b, &cfg(addr_w, records));
    let mut nl = b
        .finish()
        .map_err(|e| format!("the builder refused: {e:?}"))?;
    nl.top = name;
    from_netlist(&nl).map_err(|e| format!("the conversion refused: {e:?}"))
}

impl BrickProof for Brick {
    fn name(&self) -> &str {
        NAME
    }

    fn version(&self) -> u32 {
        1
    }

    fn kind(&self) -> BrickKind {
        BrickKind::Comb
    }

    fn sets(&self) -> Vec<SetInfo> {
        SETS.iter()
            .map(|&(a, t, role)| SetInfo {
                params: params_of(a, t),
                module: cfg(a, t).module_name().unwrap_or_default(),
                role,
                obligations: CLAIMS
                    .iter()
                    .flat_map(|(suffix, _)| {
                        let under = suffix.trim_start_matches('/');
                        let sep = if under.is_empty() { "" } else { "/" };
                        ["miter", "exhaustive"].map(|row| format!("{under}{sep}{row}"))
                    })
                    .collect(),
            })
            .collect()
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        let (a, t) = parse(params)?;
        module_as_top(a, t)
    }

    fn model_files(&self) -> Vec<(String, String)> {
        FILES
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect()
    }

    /// Combinational: no sequence of clocks.
    fn time_dependent(&self) -> bool {
        false
    }

    fn sabotages(&self) -> Vec<String> {
        FAULTS.iter().map(|(name, _)| name.to_string()).collect()
    }

    fn prove(&self, sabotage: Option<usize>, engine: &mut Engine<'_>) -> Result<String, Failure> {
        let fault = match sabotage {
            None => Fault::None,
            Some(i) => match FAULTS.get(i) {
                Some((_, f)) => *f,
                None => return Err(refusal("no such model sabotage")),
            },
        };
        let sets = self.sets();
        let tables: Vec<DecodeTable> = SETS
            .iter()
            .map(|&(a, t, _)| DecodeTable::new(a, t).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let nets: Vec<FlatNetlist> = sets
            .iter()
            .map(|s| self.build(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let models: Vec<Vec<DecodeModel>> = tables
            .iter()
            .map(|t| {
                CLAIMS
                    .iter()
                    .map(|&(_, p)| DecodeModel::wrong(t, p, fault))
                    .collect()
            })
            .collect();
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (((s, net), three), table) in sets.iter().zip(&nets).zip(&models).zip(&tables) {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            for ((suffix, _), model) in CLAIMS.iter().zip(three) {
                let claim = Claim::comb(&format!("{id}{suffix}"), "", model)
                    .with_native(native(table))
                    .with_brick(tag(self, &s.params).map_err(|e| refusal(e.to_string()))?)
                    .with_model_files(&files)
                    .map_err(|e| refusal(e.to_string()))?;
                jobs.push(Job { claim, net });
            }
        }
        engine(&jobs)
    }

    fn hostile(&self) -> Vec<String> {
        let real = params_of(SETS[0].0, SETS[0].1);
        let digest = "0".repeat(64);
        vec![
            String::new(),
            "addr_w=8".to_string(),
            format!("addr_w={};table=sha256:{digest}", SETS[0].0),
            format!("addr_w=0;table=sha256:{digest}"),
            format!("addr_w=17;table=sha256:{digest}"),
            real.replace("addr_w=", "addr_w=0"),
            real.replace("table=sha256:", "table="),
            format!("{real};x=1"),
        ]
    }
}
