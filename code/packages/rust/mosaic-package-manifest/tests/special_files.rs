//! What `parse_path` does when the thing at the path is not a plain file.
//!
//! | at the path                  | outcome                               |
//! |------------------------------|---------------------------------------|
//! | a directory                  | `NotARegularFile`                     |
//! | a named pipe (FIFO)          | `NotARegularFile`, without waiting    |
//! | a link to a FIFO             | the same: a link is judged by its end |
//! | a link to a regular file     | read, like the file itself            |
//! | a link to nothing            | an io error                           |

use mosaic_package_manifest::{parse_path, ManifestError};
use std::path::PathBuf;

/// A fresh directory under the system's temporary one, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("mosaic-manifest-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("create scratch directory");
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_directory_is_refused() {
    let scratch = Scratch::new("directory");
    assert_eq!(parse_path(&scratch.0), Err(ManifestError::NotARegularFile));
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    const MANIFEST: &str = "[package]\nname = \"mosaic-pkg-grid\"\nversion = \"0.1.0\"\n\
                            description = \"d\"\nlicense = \"MIT\"\n\n[components]\nexports = [\"Grid\"]\n\n\
                            [kernel]\nversion = \"1\"\n";

    /// `parse_path`, on another thread with a bounded wait, so that a
    /// regression fails the test instead of hanging the whole run.
    fn parse_path_promptly(path: &Path) -> Result<(), ManifestError> {
        let (done, outcome) = std::sync::mpsc::channel();
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            let _ = done.send(parse_path(&path).map(|_| ()));
        });
        outcome
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("parse_path blocked")
    }

    #[test]
    fn a_fifo_is_refused_without_waiting_for_a_writer() {
        let scratch = Scratch::new("fifo");
        let fifo = scratch.0.join("mosaic-package.toml");
        match std::process::Command::new("mkfifo").arg(&fifo).status() {
            Ok(status) if status.success() => {}
            _ => {
                eprintln!("not run: mkfifo is not available");
                return;
            }
        }
        assert_eq!(
            parse_path_promptly(&fifo),
            Err(ManifestError::NotARegularFile)
        );

        let link = scratch.0.join("link.toml");
        symlink(&fifo, &link).expect("link to the FIFO");
        assert_eq!(
            parse_path_promptly(&link),
            Err(ManifestError::NotARegularFile)
        );
    }

    #[test]
    fn a_link_to_a_regular_file_is_read_like_the_file() {
        let scratch = Scratch::new("link");
        let file = scratch.0.join("real.toml");
        let link = scratch.0.join("mosaic-package.toml");
        std::fs::write(&file, MANIFEST).expect("write manifest");
        symlink(&file, &link).expect("link to the manifest");

        let through_link = parse_path(&link).expect("a link to a manifest is read");
        assert_eq!(Ok(through_link), parse_path(&file));

        std::fs::remove_file(&file).expect("leave the link dangling");
        assert!(matches!(
            parse_path(&link),
            Err(ManifestError::TomlSyntax(message)) if message.contains("io error")
        ));
    }
}
