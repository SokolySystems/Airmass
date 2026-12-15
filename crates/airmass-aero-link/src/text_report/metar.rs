//! Derives a flight category from METAR observation groups.

use airmass_core::FlightCategory;

pub(super) fn flight_category(text: &str) -> Option<FlightCategory> {
    FlightCategory::from_metar_text(text)
}
