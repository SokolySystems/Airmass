//! AWC Data API (`https://aviationweather.gov/api/data/`) JSON schemas.

use alloc::{string::String, vec::Vec};

use serde::{Deserialize, Serialize};

use crate::observations;

/// Source-neutral hydrometeor category decoded from an AWC `wxString`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AwcPrecipKind {
    /// Clear / no falling hydrometeors.
    None,
    /// Liquid drizzle (`DZ`).
    Drizzle,
    /// Liquid rain (`RA`).
    Rain,
    /// Supercooled freezing drizzle (`FZDZ`).
    FreezingDrizzle,
    /// Supercooled freezing rain (`FZRA`).
    FreezingRain,
    /// Snow (`SN`).
    Snow,
    /// Sleet / ice pellets (`PL`).
    IcePellets,
    /// Hail / small hail (`GR`, `GS`).
    Hail,
    /// Blowing dust / sand (`DU`, `SA`, `SS`, `DS`).
    Dust,
}

/// Cloud deck inside an AWC METAR or TAF JSON payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwcCloudLayer {
    /// ICAO coverage descriptor (`CLR`, `FEW`, `SCT`, `BKN`, `OVC`, `VV`).
    pub cover: String,
    /// Base height above aerodrome elevation, feet AGL (`None` for `CLR`/`SKC`).
    #[serde(default)]
    pub base: Option<i32>,
    /// Optional convective cloud type (`CB`, `TCU`).
    #[serde(default, alias = "type", alias = "cloudType")]
    pub cloud_type: Option<String>,
}

/// METAR observation matching `https://aviationweather.gov/api/data/metar?format=json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwcMetar {
    /// ICAO station identifier (e.g. `KDOV`).
    #[serde(rename = "icaoId")]
    pub icao_id: String,
    /// Station latitude, degrees.
    #[serde(default)]
    pub lat: f64,
    /// Station longitude, degrees.
    #[serde(default)]
    pub lon: f64,
    /// Station field elevation, metres MSL.
    #[serde(default)]
    pub elev: f64,
    /// Observation timestamp, Unix seconds.
    #[serde(rename = "obsTime", default)]
    pub obs_time: i64,
    /// Air temperature, degrees Celsius.
    #[serde(default)]
    pub temp: Option<f64>,
    /// Dewpoint temperature, degrees Celsius.
    #[serde(default)]
    pub dewp: Option<f64>,
    /// Wind direction in true degrees (`None` when calm or variable).
    #[serde(default, deserialize_with = "observations::wind_direction")]
    pub wdir: Option<u16>,
    /// Sustained wind speed, knots.
    #[serde(default)]
    pub wspd: Option<u16>,
    /// Peak wind gust, knots.
    #[serde(default)]
    pub wgst: Option<u16>,
    /// Visibility string (e.g. `"10+"`, `"1.5"`, `"0.25"`).
    #[serde(default, deserialize_with = "observations::visibility")]
    pub visib: Option<String>,
    /// Altimeter setting (QNH), hPa / mb.
    #[serde(default)]
    pub altim: Option<f64>,
    /// Mean sea-level pressure (SLP), hPa / mb.
    #[serde(default)]
    pub slp: Option<f64>,
    /// Present weather contraction (`-RA`, `TSRA`, `FZRA`, `FG`, `+SN`, etc.).
    #[serde(rename = "wxString", default)]
    pub wx_string: Option<String>,
    /// Cloud layers from lowest to highest.
    #[serde(default)]
    pub clouds: Vec<AwcCloudLayer>,
    /// Lowest broken/overcast ceiling height, feet AGL.
    #[serde(default)]
    pub ceiling: Option<i32>,
    /// Raw METAR text string.
    #[serde(rename = "rawOb", default)]
    pub raw_ob: String,
}

impl AwcMetar {
    /// Validates basic meteorological and coordinate bounds for one observation.
    #[must_use]
    pub fn has_valid_fields(&self) -> bool {
        (3..=5).contains(&self.icao_id.len())
            && self.icao_id.chars().all(|c| c.is_ascii_alphanumeric())
            && !self.raw_ob.trim().is_empty()
            && self.raw_ob.len() <= 1_024
            && (-90.0..=90.0).contains(&self.lat)
            && (-180.0..=180.0).contains(&self.lon)
            && (-500.0..=6_000.0).contains(&self.elev)
            && self.temp.is_none_or(|v| (-100.0..=65.0).contains(&v))
            && self.dewp.is_none_or(|v| (-110.0..=55.0).contains(&v))
            && self
                .altim
                .or(self.slp)
                .is_none_or(|v| (800.0..=1_120.0).contains(&v))
            && self.wdir.is_none_or(|v| v <= 360)
            && self.wspd.is_none_or(|v| v <= 250)
            && self.wgst.is_none_or(|v| v <= 300)
            && self
                .clouds
                .iter()
                .all(|l| l.base.is_none_or(|h| (0..=100_000).contains(&h)))
    }

    /// Computes lowest ceiling (`BKN`/`OVC`/`VV`) in feet AGL from reported cloud layers.
    #[must_use]
    pub fn effective_ceiling_ft(&self) -> Option<i32> {
        self.ceiling.or_else(|| {
            self.clouds
                .iter()
                .filter(|c| matches!(c.cover.as_str(), "BKN" | "OVC" | "VV"))
                .filter_map(|c| c.base)
                .min()
        })
    }
}

/// Forecast period within an AWC TAF (`format=json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwcTafForecast {
    /// Period start, Unix seconds.
    #[serde(rename = "timeFrom")]
    pub time_from: i64,
    /// Period end, Unix seconds.
    #[serde(rename = "timeTo")]
    pub time_to: i64,
    /// Change indicator (`FM`, `TEMPO`, `BECMG`, `PROB30`, `PROB40`).
    #[serde(rename = "fcstChange", default)]
    pub fcst_change: Option<String>,
    /// Wind direction, true degrees.
    #[serde(default, deserialize_with = "observations::wind_direction")]
    pub wdir: Option<u16>,
    /// Wind speed, knots.
    #[serde(default)]
    pub wspd: Option<u16>,
    /// Wind gust, knots.
    #[serde(default)]
    pub wgst: Option<u16>,
    /// Visibility string (statute miles).
    #[serde(default, deserialize_with = "observations::visibility")]
    pub visib: Option<String>,
    /// Forecast weather string.
    #[serde(rename = "wxString", default)]
    pub wx_string: Option<String>,
    /// Forecast cloud layers.
    #[serde(default)]
    pub clouds: Vec<AwcCloudLayer>,
}

/// Terminal Aerodrome Forecast matching `https://aviationweather.gov/api/data/taf?format=json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwcTaf {
    /// ICAO station identifier.
    #[serde(rename = "icaoId")]
    pub icao_id: String,
    /// Station latitude, degrees.
    #[serde(default)]
    pub lat: f64,
    /// Station longitude, degrees.
    #[serde(default)]
    pub lon: f64,
    /// Station elevation, metres MSL.
    #[serde(default)]
    pub elev: f64,
    /// Issue timestamp, Unix seconds.
    #[serde(rename = "issueTime", default)]
    pub issue_time: i64,
    /// Forecast periods.
    #[serde(default)]
    pub fcsts: Vec<AwcTafForecast>,
    /// Raw TAF text.
    #[serde(rename = "rawTAF", default)]
    pub raw_taf: String,
}

/// Hazard category shared across PIREPs, SIGMETs, and G-AIRMETs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AwcHazardType {
    /// Airframe icing.
    Icing,
    /// Clear-air or convective turbulence.
    Turbulence,
    /// Deep convective thunderstorm / squall.
    Convection,
    /// Instrument conditions / mountain obscuration.
    Ifr,
    /// Low-level wind shear.
    LowLevelWindShear,
    /// Volcanic ash / dust cloud.
    AshOrDust,
}

/// Pilot report matching `/api/data/pirep?format=json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwcPirep {
    /// Observation timestamp, Unix seconds.
    #[serde(rename = "obsTime")]
    pub obs_time: i64,
    /// Latitude, degrees.
    pub lat: f64,
    /// Longitude, degrees.
    pub lon: f64,
    /// Flight level (hundreds of feet MSL).
    #[serde(rename = "fltlvl")]
    pub flight_level: i32,
    /// Reported aircraft type (`C172`, `B738`, etc.).
    #[serde(rename = "acType", default)]
    pub ac_type: String,
    /// Outside air temperature, °C.
    #[serde(default)]
    pub temp: Option<f64>,
    /// Reported turbulence intensity (`0..=4` smooth..extreme).
    #[serde(default)]
    pub turb_intensity: u8,
    /// Reported icing intensity (`0..=4` none..severe).
    #[serde(default)]
    pub icing_intensity: u8,
    /// Raw PIREP string.
    #[serde(rename = "rawOb", default)]
    pub raw_ob: String,
}

/// Domestic/International SIGMET matching `/api/data/sigmet` & `/api/data/isigmet`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwcSigmet {
    /// Advisory identifier.
    pub id: String,
    /// Hazard classification.
    pub hazard: AwcHazardType,
    /// Valid from, Unix seconds.
    #[serde(rename = "validTimeFrom")]
    pub valid_from: i64,
    /// Valid to, Unix seconds.
    #[serde(rename = "validTimeTo")]
    pub valid_to: i64,
    /// Base altitude, feet MSL.
    pub base_ft: i32,
    /// Top altitude, feet MSL.
    pub top_ft: i32,
    /// Severity (`MOD`, `SEV`, `EXTM`).
    #[serde(default)]
    pub severity: String,
    /// Polygon vertices `(lat_deg, lon_deg)`.
    pub polygon: Vec<(f64, f64)>,
    /// Storm motion direction (degrees true) and speed (knots), if convective.
    #[serde(default)]
    pub movement_dir_kt: Option<(u16, u16)>,
}

/// Graphical AIRMET matching `/api/data/gairmet?format=json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwcAirmet {
    /// Advisory tag.
    pub tag: String,
    /// Hazard classification.
    pub hazard: AwcHazardType,
    /// Valid time, Unix seconds.
    #[serde(rename = "validTime")]
    pub valid_time: i64,
    /// Forecast valid duration from `valid_time`, seconds.
    #[serde(default)]
    pub duration_s: i64,
    /// Base altitude, feet MSL.
    pub base_ft: i32,
    /// Top altitude, feet MSL.
    pub top_ft: i32,
    /// Freezing level base/top if applicable, feet MSL.
    #[serde(default)]
    pub freezing_level_ft: Option<i32>,
    /// Polygon vertices `(lat_deg, lon_deg)`.
    pub polygon: Vec<(f64, f64)>,
}

/// One altitude level inside an AWC Winds & Temperatures Aloft (`windtemp`) report.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AwcWindTempLevel {
    /// Altitude above mean sea level, feet.
    pub altitude_ft: i32,
    /// Wind direction in true degrees (`0..=360`; `None` for calm / light-and-variable `9900`).
    pub wind_dir_deg: Option<u16>,
    /// Wind speed, knots.
    pub wind_speed_kt: u16,
    /// Air temperature, °C (`None` for 3,000 ft FD levels).
    pub temp_c: Option<f64>,
}

/// Station Winds & Temperatures Aloft table matching `/api/data/windtemp`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwcWindTemp {
    /// Station code (e.g. `JFK`, `EMI`, `DOV`).
    pub station_id: String,
    /// Latitude, degrees.
    pub lat: f64,
    /// Longitude, degrees.
    pub lon: f64,
    /// Valid start timestamp, Unix seconds.
    pub valid_from: i64,
    /// Valid end timestamp, Unix seconds.
    pub valid_to: i64,
    /// Forecast levels from lowest to highest.
    pub levels: Vec<AwcWindTempLevel>,
}
