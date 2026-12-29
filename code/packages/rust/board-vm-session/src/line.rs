//! Reading one request line without trusting its length.
//!
//! `BufRead::read_line` grows its buffer until it sees a newline, so a peer
//! that never sends one can make it allocate without limit. This reader keeps
//! at most `max + 1` bytes and throws the rest of an overlong line away as it
//! streams past, which also leaves the stream positioned at the next line.

use std::io::{self, BufRead};

#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    /// End of input, with nothing left to report.
    Eof,
    /// One line without its newline (and without a `\r` before it).
    Text(Vec<u8>),
    /// A line longer than the limit. It has been consumed and discarded.
    TooLong,
}

pub fn read_line<R: BufRead>(reader: &mut R, max: usize) -> io::Result<Line> {
    let mut kept = Vec::new();
    let mut overflowed = false;
    let mut saw_anything = false;
    loop {
        let chunk = match reader.fill_buf() {
            Ok(chunk) => chunk,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if chunk.is_empty() {
            if !saw_anything {
                return Ok(Line::Eof);
            }
            break;
        }
        saw_anything = true;
        let newline = chunk.iter().position(|byte| *byte == b'\n');
        let end = newline.unwrap_or(chunk.len());
        // One byte of slack so that a `\r` does not count against the limit.
        let room = (max + 1).saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..end.min(room)]);
        overflowed |= end > room;
        let used = newline.map_or(chunk.len(), |at| at + 1);
        reader.consume(used);
        if newline.is_some() {
            break;
        }
    }
    if kept.last() == Some(&b'\r') {
        kept.pop();
    }
    if overflowed || kept.len() > max {
        Ok(Line::TooLong)
    } else {
        Ok(Line::Text(kept))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn all(input: &[u8], max: usize, buffer: usize) -> Vec<Line> {
        let mut reader = BufReader::with_capacity(buffer, input);
        let mut lines = Vec::new();
        loop {
            match read_line(&mut reader, max).unwrap() {
                Line::Eof => return lines,
                line => lines.push(line),
            }
        }
    }

    fn text(value: &str) -> Line {
        Line::Text(value.as_bytes().to_vec())
    }

    #[test]
    fn splits_lines_strips_cr_and_accepts_a_missing_final_newline() {
        for buffer in [1, 3, 64] {
            assert_eq!(
                all(b"ping\r\n\nstop", 8, buffer),
                vec![text("ping"), text(""), text("stop")]
            );
        }
        assert_eq!(all(b"", 8, 4), Vec::new());
    }

    #[test]
    fn the_limit_is_exact_and_an_overlong_line_is_discarded_whole() {
        for buffer in [1, 2, 7, 64] {
            assert_eq!(
                all(b"abcd\r\nx\n", 4, buffer),
                vec![text("abcd"), text("x")]
            );
            assert_eq!(
                all(b"abcde\nx\n", 4, buffer),
                vec![Line::TooLong, text("x")]
            );
            assert_eq!(all(b"abcdefghij", 4, buffer), vec![Line::TooLong]);
            assert_eq!(
                all(b"abcd\rzz\nx\n", 4, buffer),
                vec![Line::TooLong, text("x")]
            );
        }
    }

    struct Flaky {
        interrupted: bool,
    }

    impl io::Read for Flaky {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }

    impl BufRead for Flaky {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn consume(&mut self, _: usize) {}
    }

    #[test]
    fn interrupted_reads_retry_and_real_errors_are_returned() {
        let error = read_line(&mut Flaky { interrupted: false }, 4).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }
}
