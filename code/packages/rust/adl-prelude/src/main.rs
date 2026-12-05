//! Print the canonical ADL core PIF layer for fixture regeneration.

use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::ExitCode;

const MAX_PIF_INPUT_BYTES: u64 = 64 << 20;
const USAGE: &str =
    "usage: adl-prelude <preceding-pif-file> | adl-prelude --nat <prelude.pif> <adl-core.pif> | adl-prelude --int <prelude.pif> <adl-core.pif> <adl-nat.pif> | adl-prelude --int-additive <prelude.pif> <adl-core.pif> <adl-nat.pif> <adl-int.pif> | adl-prelude --int-multiplicative <prelude.pif> <adl-core.pif> <adl-nat.pif> <adl-int.pif> <adl-int-additive.pif> | adl-prelude --order <prelude.pif> <adl-core.pif> <adl-nat.pif> <adl-int.pif> <adl-int-additive.pif> <adl-int-multiplicative.pif>";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match generate_from_args(&args) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn generate_from_args(args: &[std::ffi::OsString]) -> Result<String, &'static str> {
    match args {
        // Shipped mode names are reserved only as bare tokens. Explicit paths
        // such as `./--nat`, `./--int`, `./--int-additive`,
        // `./--int-multiplicative`, and `./--order` still select the legacy
        // generator.
        [mode]
            if mode == "--nat"
                || mode == "--int"
                || mode == "--int-additive"
                || mode == "--int-multiplicative"
                || mode == "--order" =>
        {
            Err(USAGE)
        }
        [path] => {
            let bytes = read_pif_input(Path::new(path))
                .map_err(|_| "preceding PIF file must be a regular file no larger than 64 MiB")?;
            Ok(adl_prelude::generate(&bytes))
        }
        [mode, prelude_path, core_path] if mode == "--nat" => {
            let prelude = read_pif_input(Path::new(prelude_path))
                .map_err(|_| "PIF prelude must be a regular file no larger than 64 MiB")?;
            let core = read_pif_input(Path::new(core_path))
                .map_err(|_| "ADL core must be a regular file no larger than 64 MiB")?;
            Ok(adl_prelude::generate_nat(&prelude, &core))
        }
        [mode, prelude_path, core_path, nat_path] if mode == "--int" => {
            let prelude = read_pif_input(Path::new(prelude_path))
                .map_err(|_| "PIF prelude must be a regular file no larger than 64 MiB")?;
            let core = read_pif_input(Path::new(core_path))
                .map_err(|_| "ADL core must be a regular file no larger than 64 MiB")?;
            let nat = read_pif_input(Path::new(nat_path))
                .map_err(|_| "ADL Nat layer must be a regular file no larger than 64 MiB")?;
            adl_prelude::generate_int(&[&prelude, &core, &nat])
                .map_err(|_| "Int prefix files must be nonempty")
        }
        [mode, prelude_path, core_path, nat_path, int_path] if mode == "--int-additive" => {
            let prelude = read_pif_input(Path::new(prelude_path))
                .map_err(|_| "PIF prelude must be a regular file no larger than 64 MiB")?;
            let core = read_pif_input(Path::new(core_path))
                .map_err(|_| "ADL core must be a regular file no larger than 64 MiB")?;
            let nat = read_pif_input(Path::new(nat_path))
                .map_err(|_| "ADL Nat layer must be a regular file no larger than 64 MiB")?;
            let int = read_pif_input(Path::new(int_path))
                .map_err(|_| "ADL Int layer must be a regular file no larger than 64 MiB")?;
            adl_prelude::generate_int_additive(&[&prelude, &core, &nat, &int])
                .map_err(|_| "Int additive prefix files must be nonempty")
        }
        [mode, prelude_path, core_path, nat_path, int_path, additive_path]
            if mode == "--int-multiplicative" =>
        {
            let prelude = read_pif_input(Path::new(prelude_path))
                .map_err(|_| "PIF prelude must be a regular file no larger than 64 MiB")?;
            let core = read_pif_input(Path::new(core_path))
                .map_err(|_| "ADL core must be a regular file no larger than 64 MiB")?;
            let nat = read_pif_input(Path::new(nat_path))
                .map_err(|_| "ADL Nat layer must be a regular file no larger than 64 MiB")?;
            let int = read_pif_input(Path::new(int_path))
                .map_err(|_| "ADL Int layer must be a regular file no larger than 64 MiB")?;
            let additive = read_pif_input(Path::new(additive_path))
                .map_err(|_| "ADL additive layer must be a regular file no larger than 64 MiB")?;
            adl_prelude::generate_int_multiplicative(&[&prelude, &core, &nat, &int, &additive])
                .map_err(|_| "Int multiplicative prefix files must be nonempty")
        }
        [mode, prelude_path, core_path, nat_path, int_path, additive_path, multiplicative_path]
            if mode == "--order" =>
        {
            let prelude = read_pif_input(Path::new(prelude_path))
                .map_err(|_| "PIF prelude must be a regular file no larger than 64 MiB")?;
            let core = read_pif_input(Path::new(core_path))
                .map_err(|_| "ADL core must be a regular file no larger than 64 MiB")?;
            let nat = read_pif_input(Path::new(nat_path))
                .map_err(|_| "ADL Nat layer must be a regular file no larger than 64 MiB")?;
            let int = read_pif_input(Path::new(int_path))
                .map_err(|_| "ADL Int layer must be a regular file no larger than 64 MiB")?;
            let additive = read_pif_input(Path::new(additive_path))
                .map_err(|_| "ADL additive layer must be a regular file no larger than 64 MiB")?;
            let multiplicative = read_pif_input(Path::new(multiplicative_path)).map_err(|_| {
                "ADL multiplicative layer must be a regular file no larger than 64 MiB"
            })?;
            adl_prelude::generate_order(&[&prelude, &core, &nat, &int, &additive, &multiplicative])
                .map_err(|_| "Order prefix files must be nonempty")
        }
        _ => Err(USAGE),
    }
}

fn read_pif_input(path: &Path) -> io::Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_PIF_INPUT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid PIF file",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_PIF_INPUT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PIF_INPUT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "PIF file too large",
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::{generate_from_args, read_pif_input, MAX_PIF_INPUT_BYTES};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "adl-prelude-{label}-{}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn reads_a_small_regular_pif_input() {
        let path = temp_path("small");
        fs::write(&path, b"PIF\n").unwrap();
        assert_eq!(read_pif_input(&path).unwrap(), b"PIF\n");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn refuses_oversized_sparse_input_before_reading_it() {
        let path = temp_path("large");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_PIF_INPUT_BYTES + 1).unwrap();
        assert!(read_pif_input(&path).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn refuses_non_regular_input() {
        let path = temp_path("directory");
        fs::create_dir(&path).unwrap();
        assert!(read_pif_input(&path).is_err());
        fs::remove_dir(path).unwrap();
    }

    #[test]
    fn legacy_one_path_cli_still_generates_adl_core() {
        let path = temp_path("legacy");
        let input = b"prior layer";
        fs::write(&path, input).unwrap();
        let text = generate_from_args(&[path.as_os_str().to_owned()]).unwrap();
        assert_eq!(text, adl_prelude::generate(input));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn nat_cli_requires_and_reads_both_prior_files() {
        let prelude_path = temp_path("nat-prelude");
        let core_path = temp_path("nat-core");
        let prelude = b"pif prelude";
        let core = b"adl core";
        fs::write(&prelude_path, prelude).unwrap();
        fs::write(&core_path, core).unwrap();
        let args = [
            "--nat".into(),
            prelude_path.as_os_str().to_owned(),
            core_path.as_os_str().to_owned(),
        ];
        let text = generate_from_args(&args).unwrap();
        assert_eq!(text, adl_prelude::generate_nat(prelude, core));
        assert!(
            generate_from_args(&["--nat".into(), prelude_path.as_os_str().to_owned()]).is_err()
        );
        fs::remove_file(prelude_path).unwrap();
        fs::remove_file(core_path).unwrap();
    }
}
