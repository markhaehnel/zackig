use super::{Dimensions, Unit};

const LENGTH: Dimensions = [1, 0, 0, 0];
const AREA: Dimensions = [2, 0, 0, 0];
const VOLUME: Dimensions = [3, 0, 0, 0];
const MASS: Dimensions = [0, 1, 0, 0];
const TIME: Dimensions = [0, 0, 1, 0];
const SPEED: Dimensions = [1, 0, -1, 0];
const DATA: Dimensions = [0, 0, 0, 1];

const fn linear(
    symbol: &'static str,
    dimensions: Dimensions,
    numerator: i64,
    denominator: i64,
) -> Unit {
    Unit {
        symbol,
        dimensions,
        scale: (numerator, denominator),
        offset: None,
    }
}

// Base units are metres, kilograms, seconds and bits. Absolute temperature
// has its own affine conversion to kelvin: (reading + offset) * scale.
const CATALOG: &[(Unit, &str)] = &[
    (linear("mm", LENGTH, 1, 1000), "millimeter millimetre"),
    (linear("cm", LENGTH, 1, 100), "centimeter centimetre"),
    (linear("m", LENGTH, 1, 1), "meter metre"),
    (linear("km", LENGTH, 1000, 1), "kilometer kilometre"),
    (linear("in", LENGTH, 127, 5000), "inch inches"),
    (linear("ft", LENGTH, 381, 1250), "foot feet"),
    (linear("yd", LENGTH, 1143, 1250), "yard"),
    (linear("mi", LENGTH, 201168, 125), "mile"),
    (linear("mm²", AREA, 1, 1000000), ""),
    (linear("cm²", AREA, 1, 10000), ""),
    (linear("m²", AREA, 1, 1), ""),
    (linear("km²", AREA, 1000000, 1), ""),
    (linear("ft²", AREA, 145161, 1562500), ""),
    (linear("in²", AREA, 16129, 25000000), ""),
    (linear("ha", AREA, 10000, 1), "hectare"),
    (linear("mm³", VOLUME, 1, 1000000000), ""),
    (linear("cm³", VOLUME, 1, 1000000), ""),
    (linear("m³", VOLUME, 1, 1), ""),
    (linear("ft³", VOLUME, 55306341, 1953125000), ""),
    (linear("in³", VOLUME, 2048383, 125000000000), ""),
    (linear("L", VOLUME, 1, 1000), "liter litre"),
    (linear("mL", VOLUME, 1, 1000000), "milliliter millilitre"),
    (linear("mg", MASS, 1, 1000000), "milligram"),
    (linear("g", MASS, 1, 1000), "gram"),
    (linear("kg", MASS, 1, 1), "kilogram"),
    (linear("lb", MASS, 45359237, 100000000), "pound lbs"),
    (linear("oz", MASS, 45359237, 1600000000), "ounce"),
    (linear("ms", TIME, 1, 1000), "millisecond"),
    (linear("s", TIME, 1, 1), "sec second"),
    (linear("min", TIME, 60, 1), "minute mins"),
    (linear("h", TIME, 3600, 1), "hr hour"),
    (linear("d", TIME, 86400, 1), "day"),
    (linear("wk", TIME, 604800, 1), "week"),
    (linear("m/s", SPEED, 1, 1), "mps"),
    (linear("km/h", SPEED, 5, 18), "kph kmph"),
    (linear("mph", SPEED, 1397, 3125), ""),
    (linear("b", DATA, 1, 1), "bit"),
    (linear("B", DATA, 8, 1), "byte"),
    (linear("kb", DATA, 1000, 1), "kilobit"),
    (linear("kB", DATA, 8000, 1), "kilobyte"),
    (linear("Mb", DATA, 1000000, 1), "megabit"),
    (linear("MB", DATA, 8000000, 1), "megabyte"),
    (linear("Gb", DATA, 1000000000, 1), "gigabit"),
    (linear("GB", DATA, 8000000000, 1), "gigabyte"),
    (linear("Tb", DATA, 1000000000000, 1), "terabit"),
    (linear("TB", DATA, 8000000000000, 1), "terabyte"),
    (linear("KiB", DATA, 8 << 10, 1), "kibibyte"),
    (linear("MiB", DATA, 8 << 20, 1), "mebibyte"),
    (linear("GiB", DATA, 8 << 30, 1), "gibibyte"),
    (linear("TiB", DATA, 8 << 40, 1), "tebibyte"),
    (
        Unit {
            offset: Some((27315, 100)),
            ..linear("°C", [0; 4], 1, 1)
        },
        "celsius",
    ),
    (
        Unit {
            offset: Some((45967, 100)),
            ..linear("°F", [0; 4], 5, 9)
        },
        "fahrenheit",
    ),
    (
        Unit {
            offset: Some((0, 1)),
            ..linear("K", [0; 4], 1, 1)
        },
        "kelvin",
    ),
];

impl Unit {
    pub fn parse(name: &str) -> Option<Self> {
        let name = match name {
            "C" => "°C",
            "F" => "°F",
            "l" => "L",
            "ml" => "mL",
            "KB" => "kB",
            "Kb" => "kb",
            "mi/h" => "mph",
            other => other,
        };
        let word = name.to_ascii_lowercase();
        CATALOG
            .iter()
            .find(|(unit, aliases)| {
                unit.symbol == name
                    || aliases
                        .split_ascii_whitespace()
                        .any(|alias| word == alias || word.strip_suffix('s') == Some(alias))
            })
            .map(|(unit, _)| *unit)
    }
    pub(crate) fn is_mass(self) -> bool {
        self.dimensions == MASS
    }
    pub(crate) fn is_time(self) -> bool {
        self.dimensions == TIME
    }
    pub(super) fn base(dimensions: Dimensions) -> Self {
        CATALOG
            .iter()
            .find(|(unit, _)| {
                unit.dimensions == dimensions && unit.scale == (1, 1) && unit.offset.is_none()
            })
            .map(|(unit, _)| *unit)
            .unwrap_or_else(|| linear("", dimensions, 1, 1))
    }
}
