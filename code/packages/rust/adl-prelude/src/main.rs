//! Print the canonical ADL core PIF layer for fixture regeneration.

use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::ExitCode;

const MAX_PIF_INPUT_BYTES: u64 = 64 << 20;

fn main() -> ExitCode {
    let Some(path) = env::args_os().nth(1) else {
        eprintln!("usage: adl-prelude <preceding-pif-file>");
        return ExitCode::from(2);
    };
    let bytes = match read_pif_input(Path::new(&path)) {
        Ok(bytes) => bytes,
        Err(_) => {
            eprintln!("preceding PIF file must be a regular file no larger than 64 MiB");
            return ExitCode::from(2);
        }
    };
    print!("{}", adl_prelude::generate(&bytes));
    ExitCode::SUCCESS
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
    use super::{read_pif_input, MAX_PIF_INPUT_BYTES};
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
}
