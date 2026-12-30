//! # The brick `rom-image`: a ROM built from gates (ING05 4.1, slice B2)
//!
//! ```text
//!   real  addr_w=8 data_w=8   240 listed words, the last 16 addresses unprogrammed
//!   twin  addr_w=3 data_w=4   [9, 0, 6, F, 1, 5], addresses 6 and 7 unprogrammed
//! ```
//!
//! The image is a parameter.  Its digest is in the params (`image=sha256:...`) and in the module
//! name, so two images never share a claim or a module.  A digest cannot be inverted, so this
//! program can build only the images written here.  The real image is written as a formula,
//! `((a*a + 7a + 0x3E) ^ (a >> 4)) mod 256`: it is a test pattern, not anybody's program.
//!
//! Rows per parameter set: `miter` (the netlist equals the model on every address, SAT and DRAT,
//! `checked`) and `exhaustive` (**every address**, against the plain-integer model too).
//!
//! Only `read=async` is registered: a brick has one kind, and `read=sync1` is sequential.
//! `hnl-bricks-mem` builds and simulates it, but it has no claim and cannot be cited.

use crate::kit::{claim_id, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_models::models::rom_image::{native, Fault, RomImageModel, RomModel, FILES};
use hnl_bricks_mem::{rom_image_module, RomImageCfg, RomRead};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "rom-image";

/// The registered parameter sets: `(addr_w, data_w, role)`.
const SETS: [(usize, usize, Role); 2] = [(8, 8, Role::Real), (3, 4, Role::Twin)];

/// The model sabotages.
const FAULTS: [(&str, Fault); 3] = [
    ("one-word-changed", Fault::OneWordChanged),
    ("top-address-bit-ignored", Fault::TopAddressBitIgnored),
    ("unlisted-word-reads-one", Fault::UnlistedReadsOne),
];

/// The image of the registered set of `addr_w` address bits.
pub fn image(addr_w: usize) -> Vec<u64> {
    if addr_w == 8 {
        (0..240u64)
            .map(|a| ((a * a + 7 * a + 0x3E) ^ (a >> 4)) & 0xFF)
            .collect()
    } else {
        vec![0x9, 0x0, 0x6, 0xF, 0x1, 0x5]
    }
}

/// The builder's configuration of a registered set.
pub fn cfg(addr_w: usize, data_w: usize) -> RomImageCfg {
    RomImageCfg {
        addr_w,
        data_w,
        image: image(addr_w),
        read: RomRead::Async,
    }
}

/// The canonical params of a registered set (empty if `brick-kit` refuses the image, which a
/// test forbids).
fn params_of(addr_w: usize, data_w: usize) -> String {
    let words = image(addr_w);
    let Ok(blob) = brick_kit::blob::image(&words, data_w as u32) else {
        return String::new();
    };
    brick_kit::Params::new()
        .int("addr_w", addr_w as u64)
        .int("data_w", data_w as u64)
        .blob("image", &blob)
        .token("read", "async")
        .canonical()
        .unwrap_or_default()
}

/// The registered set whose canonical params are exactly `params`, or a refusal.
fn parse(params: &str) -> Result<(usize, usize), String> {
    SETS.iter()
        .find(|&&(a, d, _)| params_of(a, d) == params && !params.is_empty())
        .map(|&(a, d, _)| (a, d))
        .ok_or_else(|| "the params are not those of a registered image".to_string())
}

/// The module of the builder as the top of a flat netlist, and its name.
fn module_as_top(addr_w: usize, data_w: usize) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = rom_image_module(&mut b, &cfg(addr_w, data_w));
    let mut nl = b
        .finish()
        .map_err(|e| format!("the builder refused: {e:?}"))?;
    nl.top = name.clone();
    let flat = from_netlist(&nl).map_err(|e| format!("the conversion refused: {e:?}"))?;
    Ok((flat, name))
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
            .map(|&(a, d, role)| SetInfo {
                params: params_of(a, d),
                module: cfg(a, d).module_name().unwrap_or_default(),
                role,
                obligations: vec!["miter".to_string(), "exhaustive".to_string()],
            })
            .collect()
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        let (a, d) = parse(params)?;
        module_as_top(a, d).map(|(net, _)| net)
    }

    fn model_files(&self) -> Vec<(String, String)> {
        FILES
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect()
    }

    /// A combinational table: no sequence of clocks.
    fn time_dependent(&self) -> bool {
        false
    }

    /// None expected: the K4 sweep (row 5c) must find no mutant that only the claims' own
    /// environment keeps equivalent.
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
        None
    }

    fn no_size_parameter(&self) -> bool {
        false
    }

    /// The miter does not collapse: the netlist has cells to compare.
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        None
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
        let roms: Vec<RomModel> = SETS
            .iter()
            .map(|&(a, d, _)| RomModel::new(a as u64, d as u64, &image(a)).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let nets: Vec<FlatNetlist> = sets
            .iter()
            .map(|s| self.build(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let models: Vec<RomImageModel> = roms
            .iter()
            .map(|r| RomImageModel::wrong(r, fault))
            .collect();
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (((s, net), model), rom) in sets.iter().zip(&nets).zip(&models).zip(&roms) {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            let claim = Claim::comb(&id, "", model)
                .with_native(native(rom))
                .with_brick(tag(self, &s.params).map_err(|e| refusal(e.to_string()))?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            jobs.push(Job { claim, net });
        }
        engine(&jobs)
    }

    fn hostile(&self) -> Vec<String> {
        let real = params_of(8, 8);
        let digest = "0".repeat(64);
        vec![
            String::new(),
            "addr_w=8".to_string(),
            format!("addr_w=8;data_w=8;image=sha256:{digest};read=async"),
            format!("addr_w=0;data_w=8;image=sha256:{digest};read=async"),
            format!("addr_w=17;data_w=8;image=sha256:{digest};read=async"),
            real.replace("addr_w=8", "addr_w=9"),
            real.replace("data_w=8", "data_w=16"),
            real.replace("read=async", "read=sync1"),
            format!("{real};x=1"),
        ]
    }
}
