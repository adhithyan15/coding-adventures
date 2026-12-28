//! Small boundary checks for the adapter's two simultaneous representations.
use safex_regex::{compile, CaptureMode, Options, RegexError, RegexMatch};
use safex_vm::{Match, MatchError, MatchResource};
use std::mem::size_of;
use std::ops::Range;

fn options(captures: CaptureMode, limit: usize) -> Options<'static> {
    let mut options = Options::rust();
    options.captures = captures;
    options.limits.max_result_bytes = limit;
    options
}

fn limit_error(limit: usize) -> RegexError {
    RegexError::Match(MatchError::LimitExceeded {
        resource: MatchResource::ResultBytes,
        limit: limit as u64,
    })
}

#[test]
fn find_includes_discarded_group_slots_and_both_match_headers() {
    for mode in [CaptureMode::Keep, CaptureMode::Discard] {
        let re = compile("(a)(b)", &options(mode, 4096)).unwrap();
        let core = re.checked().find("ab").unwrap().unwrap();
        let need = size_of::<Match>()
            + core.captures.capacity() * size_of::<Option<Range<usize>>>()
            + size_of::<RegexMatch>()
            + 2 * size_of::<Option<Range<usize>>>();
        let expected = re.find("ab").unwrap();
        assert_eq!(expected.as_ref().unwrap().groups.len(), 2);
        if mode == CaptureMode::Discard {
            assert_eq!(expected.as_ref().unwrap().groups, [None, None]);
        }
        assert_eq!(
            compile("(a)(b)", &options(mode, need)).unwrap().find("ab"),
            Ok(expected)
        );
        assert_eq!(
            compile("(a)(b)", &options(mode, need - 1))
                .unwrap()
                .find("ab"),
            Err(limit_error(need - 1))
        );
    }
}

#[test]
fn iteration_admits_the_whole_conversion_before_allocating_it() {
    for mode in [CaptureMode::Keep, CaptureMode::Discard] {
        let re = compile("(a)(b)", &options(mode, 4096)).unwrap();
        let core = re.checked().find_all("abab").unwrap();
        let core_bytes = core.capacity() * size_of::<Match>()
            + core
                .iter()
                .map(|m| m.captures.capacity() * size_of::<Option<Range<usize>>>())
                .sum::<usize>();
        let need = core_bytes
            + core.len() * (size_of::<RegexMatch>() + 2 * size_of::<Option<Range<usize>>>());
        let expected = re.find_all("abab").unwrap();
        assert_eq!(expected.len(), 2);
        assert_eq!(
            compile("(a)(b)", &options(mode, need))
                .unwrap()
                .find_all("abab"),
            Ok(expected)
        );
        assert_eq!(
            compile("(a)(b)", &options(mode, need - 1))
                .unwrap()
                .find_all("abab"),
            Err(limit_error(need - 1))
        );
    }
}

#[test]
fn no_result_requires_no_conversion_room() {
    let re = compile("(a)(b)", &options(CaptureMode::Discard, 0)).unwrap();
    assert_eq!(re.find("xx"), Ok(None));
    assert_eq!(re.find_all("xx"), Ok(vec![]));
    assert_eq!(re.is_match("ab"), Ok(true));
}
