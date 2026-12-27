use time::{
    OffsetDateTime, PrimitiveDateTime, UtcOffset,
    format_description::well_known::{Iso8601, Rfc3339},
};

pub fn timestamp(raw: &str) -> Option<i64> {
    if let Ok(utc) = OffsetDateTime::parse(raw, &Rfc3339) {
        return Some(utc.unix_timestamp());
    }
    // ReManga publishes zone-less wall times in Moscow.
    Some(
        PrimitiveDateTime::parse(raw, &Iso8601::DEFAULT)
            .ok()?
            .assume_offset(UtcOffset::from_hms(3, 0, 0).ok()?)
            .unix_timestamp(),
    )
}

#[test]
fn timeline_moscow_and_utc() {
    let utc = timestamp("2026-12-27T08:09:35Z").unwrap();
    assert_eq!(timestamp("2026-12-27T11:09:35.1331"), Some(utc));
    assert_eq!(timestamp("2026-12-27T11:09:35"), Some(utc));
    assert_eq!(timestamp("unknown"), None);
}
