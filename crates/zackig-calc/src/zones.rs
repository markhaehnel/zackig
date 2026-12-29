use crate::CalcError;
use jiff::tz::TimeZone;

pub type Cities = &'static [(&'static str, &'static str)];

pub(crate) const CITIES: Cities = &[
    ("Berlin", "Europe/Berlin"),
    ("London", "Europe/London"),
    ("Paris", "Europe/Paris"),
    ("New York", "America/New_York"),
    ("Los Angeles", "America/Los_Angeles"),
    ("San Francisco", "America/Los_Angeles"),
    ("Chicago", "America/Chicago"),
    ("Tokyo", "Asia/Tokyo"),
    ("Singapore", "Asia/Singapore"),
    ("Sydney", "Australia/Sydney"),
];

pub fn resolve_city(name: &str) -> Result<TimeZone, CalcError> {
    resolve(name, CITIES)
}

pub(crate) fn resolve(name: &str, cities: Cities) -> Result<TimeZone, CalcError> {
    let name = name.trim();
    let id = cities
        .iter()
        .find(|(city, _)| city.eq_ignore_ascii_case(name))
        .map_or(name, |(_, zone)| *zone);
    if id.len() > 128
        || !id.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
        })
    {
        return Err(CalcError::UnknownCity);
    }
    TimeZone::get(id).map_err(|_| CalcError::UnknownCity)
}
