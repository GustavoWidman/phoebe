use jiff::Timestamp;

use super::zone;
use crate::{
    cli::when::{Clock, Length, When},
    web::wire::Ms,
};

/// 15:42 on 2026-11-25, three hours behind UTC
fn clock() -> Clock {
    Clock::new(&zone(), Ms(1_795_632_120_000))
}

#[test]
fn a_moment_is_told_in_many_ways() {
    let moments = [
        ("90s", "2026-11-25 15:40:30"),
        ("2h13m", "2026-11-25 13:29:00"),
        ("1w", "2026-11-18 15:42:00"),
        ("15:41", "2026-11-25 15:41:00"),
        ("15:42:00.000", "2026-11-25 15:42:00"),
        // still to come today, so it is yesterday's
        ("15:43", "2026-11-24 15:43:00"),
        ("8:00", "2026-11-25 08:00:00"),
        ("2026-11-24 8:05", "2026-11-24 08:05:00"),
        ("2026-11-24", "2026-11-24 00:00:00"),
        ("2026-11-24 23:59", "2026-11-24 23:59:00"),
        ("2026-11-24T23:59:30", "2026-11-24 23:59:30"),
        ("2026-11-24T23:59:30Z", "2026-11-24 20:59:30"),
        ("2026-11-24T23:59:30+01:00", "2026-11-24 19:59:30"),
    ];
    let clock = clock();
    for (text, expected) in moments {
        let at = clock.at(&text.parse::<When>().unwrap());
        assert_eq!(clock.moment(at), expected, "{text}");
    }
    let at = clock.at(&"13:07:05.123".parse().unwrap());
    assert_eq!(clock.exact(at), "2026-11-25T13:07:05.123-03:00");
}

#[test]
fn what_is_no_moment_is_refused() {
    for text in [
        "",
        "yesterday",
        "15",
        "15x",
        "25:00",
        "8:0",
        ":30",
        "-1h",
        "0s",
        "2026-13-01",
        "1h 5m",
        "1969-01-01",
        "9999999999999w",
    ] {
        let error = text.parse::<When>().unwrap_err();
        assert!(error.contains("is not a moment such as 15m"), "{error}");
    }
}

/// whatever is printed as a time is taken as one
#[test]
fn a_time_printed_is_read_back() {
    let clock = clock();
    let at = Ms(clock.now.0 - 7_200_877);
    let moment = |text: &str| clock.at(&text.parse().unwrap());
    let second = Ms(at.0 - at.0 % 1_000);
    assert_eq!(moment(&clock.time(at)), second);
    assert_eq!(moment(&clock.moment(at)), second);
    assert_eq!(moment(&clock.exact(at)), at);
}

#[test]
fn a_length_is_told_by_its_two_largest_units() {
    let lengths = [
        (0, "0s"),
        (59_999, "59s"),
        (60_000, "1m"),
        (3_723_000, "1h2m"),
        (3_605_000, "1h"),
        (8 * 86_400_000 + 3_600_000, "8d1h"),
    ];
    for (ms, expected) in lengths {
        assert_eq!(Length(ms).to_string(), expected);
    }
    assert_eq!("1h2m".parse(), Ok(Length(3_720_000)));
}

#[test]
fn a_stretch_tells_what_its_ends_share_once() {
    let clock = clock();
    let now = clock.now;
    let ago = |ms: i64| Ms(now.0 - ms);
    assert_eq!(
        clock.stretch(ago(3_600_000), now),
        "2026-11-25 14:42:00 to 15:42:00 (-03:00)"
    );
    assert_eq!(
        clock.stretch(ago(86_400_000), now),
        "2026-11-24 15:42:00 to 2026-11-25 15:42:00 (-03:00)"
    );
    // where the clocks went back an hour in between
    let zone = jiff::tz::TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
    let at = |text: &str| Ms(text.parse::<Timestamp>().unwrap().as_millisecond());
    assert_eq!(
        Clock::new(&zone, now).stretch(at("2026-11-01T05:30:00Z"), at("2026-11-01T06:30:00Z")),
        "2026-11-01 01:30:00 (-04:00) to 01:30:00 (-05:00)"
    );
}

#[test]
fn time_runs_forward_and_not_past_now() {
    let clock = clock();
    let when = |text: &str| Some(text.parse::<When>().unwrap());
    let window = |since, until| {
        clock
            .window(when(since).as_ref(), when(until).as_ref())
            .map_err(|refusal| refusal.to_string())
    };
    assert!(window("2h", "1h").is_ok());
    assert_eq!(
        window("1h", "2h").unwrap_err(),
        "there is no time from 2026-11-25 14:42:00 to 2026-11-25 13:42:00"
    );
    assert_eq!(
        window("2026-11-26", "2026-11-27").unwrap_err(),
        "there is no time from 2026-11-26 00:00:00 to 2026-11-25 15:42:00, which is now"
    );
}
