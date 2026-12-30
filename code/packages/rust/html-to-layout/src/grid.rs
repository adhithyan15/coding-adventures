//! Grid placement and track lists, bounded by
//! [`MAX_GRID_TRACKS`](crate::limits::MAX_GRID_TRACKS).
//!
//! CSS lets a user agent clamp an over-large grid: lines and spans outside the
//! grid it supports are moved to its edge, and the declaration stays valid.
//! With `M = MAX_GRID_TRACKS` the invariant after [`clamp_placement`] is
//!
//! ```text
//! 1 <= start <= M        1 <= end <= M + 1        1 <= span <= M
//! start - 1 + span <= M  (when a start line is given)
//! ```
//!
//! so no item can reach past the `2M`th track, however it is written (an item
//! with only an end line may still span backwards from it).

use layout_grid::{GridItemStyle, GridTrack};

use crate::limits::{MAX_GRID_TRACKS, MAX_LENGTH};

/// A positive integer written in digits, saturating at `maximum`. Signs, zero
/// and anything else are not a grid line.
pub(crate) fn positive_clamped(token: &str, maximum: usize) -> Option<usize> {
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // Only overflow can make a digit string fail to parse.
    let value = token.parse::<usize>().unwrap_or(usize::MAX);
    (value > 0).then_some(value.min(maximum))
}

pub(crate) fn apply_grid_line(
    item: &mut GridItemStyle,
    column: bool,
    start: bool,
    value: &[String],
) {
    if value.first().is_some_and(|token| token == "auto") {
        set_grid_line(item, column, start, None);
        return;
    }
    if let Some(span) = value
        .iter()
        .position(|token| token == "span")
        .and_then(|index| value.get(index.saturating_add(1)))
        .and_then(|token| positive_clamped(token, MAX_GRID_TRACKS))
    {
        if column {
            item.column_span = span;
        } else {
            item.row_span = span;
        }
        return;
    }
    let maximum = MAX_GRID_TRACKS.saturating_add(usize::from(!start));
    let line = value
        .iter()
        .find_map(|token| positive_clamped(token, maximum));
    set_grid_line(item, column, start, line);
}

fn set_grid_line(item: &mut GridItemStyle, column: bool, start: bool, value: Option<usize>) {
    match (column, start) {
        (true, true) => item.column_start = value,
        (true, false) => item.column_end = value,
        (false, true) => item.row_start = value,
        (false, false) => item.row_end = value,
    }
}

/// Keep an item's span inside the grid once every longhand has been applied.
pub(crate) fn clamp_placement(item: &mut GridItemStyle) {
    let clamp = |start: Option<usize>, span: usize| match start {
        Some(start) => {
            let room = MAX_GRID_TRACKS.saturating_add(1);
            span.min(room.saturating_sub(start.min(MAX_GRID_TRACKS)))
        }
        None => span.min(MAX_GRID_TRACKS),
    };
    item.column_span = clamp(item.column_start, item.column_span).max(1);
    item.row_span = clamp(item.row_start, item.row_span).max(1);
}

/// A `grid-template-columns`/`rows` value, with `repeat()` expanded here so
/// that the expansion is bounded. CSS forbids nesting `repeat()`.
pub(crate) fn parse_track_list(source: &str) -> Option<Vec<GridTrack>> {
    let mut tracks = Vec::new();
    for token in split_top_level(source, ' ') {
        let repeat = token
            .strip_prefix("repeat(")
            .and_then(|rest| rest.strip_suffix(')'));
        if let Some(inner) = repeat {
            let (count, list) = inner.split_once(',')?;
            let count = positive_clamped(count.trim(), MAX_GRID_TRACKS)?;
            let list = split_top_level(list, ' ')
                .into_iter()
                .take(MAX_GRID_TRACKS)
                .map(parse_track)
                .collect::<Option<Vec<_>>>()?;
            if list.is_empty() {
                return None;
            }
            let wanted = count.saturating_mul(list.len());
            let room = MAX_GRID_TRACKS.saturating_sub(tracks.len());
            tracks.extend(list.iter().cycle().take(wanted.min(room)).cloned());
        } else {
            let track = parse_track(token)?;
            if tracks.len() < MAX_GRID_TRACKS {
                tracks.push(track);
            }
        }
    }
    (!tracks.is_empty()).then_some(tracks)
}

/// One track. The shared parser recurses on `minmax()`, which CSS also forbids
/// nesting, so nesting is rejected before it is called.
pub(crate) fn parse_track(source: &str) -> Option<GridTrack> {
    if source.matches('(').count() > 1 {
        return None;
    }
    GridTrack::parse(source).ok().map(clamp_track)
}

fn clamp_track(track: GridTrack) -> GridTrack {
    match track {
        GridTrack::Points(value) => GridTrack::Points(value.min(MAX_LENGTH)),
        GridTrack::Percent(value) => GridTrack::Percent(value.min(MAX_LENGTH)),
        GridTrack::Fraction(value) => GridTrack::Fraction(value.min(MAX_LENGTH)),
        GridTrack::MinMax(minimum, maximum) => GridTrack::MinMax(
            Box::new(clamp_track(*minimum)),
            Box::new(clamp_track(*maximum)),
        ),
        other => other,
    }
}

/// Split on `separator` (a space means any whitespace) outside parentheses.
fn split_top_level(source: &str, separator: char) -> Vec<&str> {
    let mut depth = 0usize;
    source
        .split(move |character: char| {
            match character {
                '(' => depth = depth.saturating_add(1),
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0
                && (character == separator || (separator == ' ' && character.is_whitespace()))
        })
        .filter(|part| !part.is_empty())
        .collect()
}
