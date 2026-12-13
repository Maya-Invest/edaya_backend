use chrono::SecondsFormat;
use edaya_school::domain::{Instant, Kind};

pub(crate) fn role(kind: Kind) -> &'static str {
    match kind {
        Kind::Staff => "staff",
        Kind::Guardian => "guardian",
        Kind::Teacher => "teacher",
        Kind::Student => "student",
    }
}

pub(crate) fn at(t: Instant) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}
