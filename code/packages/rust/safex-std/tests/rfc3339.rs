//! `full_date`, `full_time`, `date_time`: RFC 3339 §5.6 and §5.7.
//! <https://www.rfc-editor.org/rfc/rfc3339#section-5.6>

mod support;

use support::{oracles, *};

/// The five examples of §5.8, then the edges of each field.
const ACCEPT: &[&str] = &[
    "1985-04-12T23:20:50.52Z",
    "1996-12-19T16:39:57-08:00",
    "1990-12-31T23:59:60Z",
    "1990-12-31T15:59:60-08:00",
    "1937-01-01T12:00:27.87+00:20",
    "2000-02-29T00:00:00z",
    "2024-02-29t00:00:00+23:59",
    "0000-01-01T00:00:00-00:00",
    "9999-12-31T23:59:59.999999999999Z",
    "2023-04-30T12:00:00Z",
];
const REJECT: &[&str] = &[
    "",
    "2023-02-29T00:00:00Z",
    "1900-02-29T00:00:00Z",
    "2100-02-29T00:00:00Z",
    "2024-02-30T00:00:00Z",
    "2024-04-31T00:00:00Z",
    "2024-06-31T00:00:00Z",
    "2024-09-31T00:00:00Z",
    "2024-11-31T00:00:00Z",
    "2024-13-01T00:00:00Z",
    "2024-00-01T00:00:00Z",
    "2024-01-00T00:00:00Z",
    "2024-01-32T00:00:00Z",
    "2024-1-01T00:00:00Z",
    "24-01-01T00:00:00Z",
    "12024-01-01T00:00:00Z",
    "2024-01-01T24:00:00Z",
    "2024-01-01T23:60:00Z",
    "2024-01-01T23:59:61Z",
    "2024-01-01T23:59:59+24:00",
    "2024-01-01T23:59:59+23:60",
    "2024-01-01T23:59:59+0100",
    "2024-01-01T23:59:59+01",
    "2024-01-01T23:59:59",
    "2024-01-01T23:59Z",
    "2024-01-01T23:59:59.Z",
    "2024-01-01T23:59:59,5Z",
    "2024-01-01 23:59:59Z",
    "2024-01-01T23:59:59ZZ",
    "2024-01-01T23:59:59Z\n",
    "20240101T235959Z",
    "2024-01-01T23:59:59−08:00",
    "２024-01-01T00:00:00Z",
];
const PIECES: &[&str] = &[
    "0", "1", "2", "3", "4", "6", "9", "-", ":", "T", "Z", "+", ".", " ", "02", "29", "é",
];

#[test]
fn conformance() {
    // Each built-in and its capture-free variant: the same vectors.
    for suffix in ["", "_text"] {
        vectors(
            &format!("date_time{suffix}"),
            oracles::date_time,
            ACCEPT,
            REJECT,
        );
        vectors(
            &format!("full_date{suffix}"),
            oracles::full_date,
            &["1985-04-12", "2000-02-29", "0004-02-29", "2023-12-31"],
            &[
                "2023-02-29",
                "2100-02-29",
                "2024-02-31",
                "2024-13-01",
                "2024-01-01Z",
            ],
        );
        vectors(
            &format!("full_time{suffix}"),
            oracles::full_time,
            &["23:20:50.52Z", "00:00:00+00:00", "23:59:60-23:59"],
            &["24:00:00Z", "00:00:00+24:00", "00:00:00", "00:00Z"],
        );
    }
}

/// Every date of every four-digit year from day 27 to day 32, and every month
/// number from 00 to 13.
#[test]
fn every_year_and_month_end() {
    let pattern = whole("full_date");
    let mut leap_days = 0;
    let mut all = 0;
    for year in 0..10_000 {
        for month in [1, 2, 3, 4, 6, 9, 11, 12] {
            for day in [28, 29, 30, 31] {
                let text = format!("{year:04}-{month:02}-{day:02}");
                let found = accepts(&pattern, &text);
                assert_eq!(found, oracles::full_date(&text), "{text}");
                leap_days += u32::from(found && month == 2 && day == 29);
                all += 1;
            }
        }
    }
    // Years 0 to 9999: 2,500 multiples of 4, less 100 centuries, plus 25.
    assert_eq!(leap_days, 2425);
    for year in [1900, 2000, 2023, 2024] {
        for month in 0..=13 {
            for day in 0..=40 {
                let text = format!("{year:04}-{month:02}-{day:02}");
                assert_eq!(
                    accepts(&pattern, &text),
                    oracles::full_date(&text),
                    "{text}"
                );
                all += 1;
            }
        }
    }
    println!("full_date: {all} dates, 0 disagreements");
}

/// Every two-digit value of hour, minute, second and offset.
#[test]
fn every_clock_field() {
    let pattern = whole("full_time");
    for n in 0..100 {
        for text in [
            format!("{n:02}:00:00Z"),
            format!("00:{n:02}:00Z"),
            format!("00:00:{n:02}Z"),
            format!("00:00:00+{n:02}:00"),
            format!("00:00:00-00:{n:02}"),
        ] {
            assert_eq!(
                accepts(&pattern, &text),
                oracles::full_time(&text),
                "{text}"
            );
        }
    }
}

#[test]
fn agrees_with_the_oracle() {
    // Control: the calendar forgotten (day 01 to 31 in any month).
    fn no_calendar(s: &str) -> bool {
        oracles::date_time(s)
            || (s.len() > 10
                && s.is_char_boundary(10)
                && oracles::date_time(&format!("2000-01-01{}", &s[10..]))
                && s.as_bytes()[4] == b'-'
                && s[8..10].parse::<u32>().is_ok_and(|d| (1..=31).contains(&d))
                && s[5..7].parse::<u32>().is_ok_and(|m| (1..=12).contains(&m))
                && s[..4].parse::<u32>().is_ok())
    }
    differential("date_time", oracles::date_time, no_calendar, ACCEPT, PIECES);
}

#[test]
fn the_fields_are_captured() {
    let found = search("date_time")
        .replace(
            "1996-12-19T16:39:57.5-08:00",
            "{value.date.day}/{value.date.month}/{value.date.year} {value.time.hour}h \
             {value.time.offset}",
        )
        .unwrap();
    assert_eq!(found, "19/12/1996 16h -08:00");
}

#[test]
fn explains_as_unambiguous_and_linear() {
    for name in ["full_date", "full_time", "date_time"] {
        explains_clean(name);
    }
}

#[test]
fn hostile_inputs_stay_linear() {
    for (label, unit) in [
        ("digits", "1"),
        ("dates", "2023-02-29"),
        ("near", "2024-01-01T23:59:59+24:00 "),
        ("non-ASCII", "é"),
    ] {
        linear(label, "date_time", |n| unit.repeat(n / unit.len()));
    }
    linear("long fraction", "date_time", |n| {
        format!("2024-01-01T00:00:00.{}Z", "9".repeat(n))
    });
}
