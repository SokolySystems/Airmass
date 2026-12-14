//! Synchronous `#![no_std]` adapter that decodes AWC Data API JSON payloads, raw
//! METAR/SPECI text, and FD/FB winds aloft groups into typed schemas and
//! [`airmass_core::WeatherIngress`] records.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

mod error;
mod ingress;
mod ingress_advisory;
mod observations;
mod parse;
mod schema;

#[cfg(test)]
mod tests;

pub use error::AwcError;
pub use ingress::{
    metar_to_ingress, metars_json_to_ingress, parse_airmets_json, parse_metars_json,
    parse_pireps_json, parse_sigmets_json, parse_tafs_json, taf_to_ingress,
};
pub use ingress_advisory::{
    airmet_to_ingress, airmets_json_to_ingress, sigmet_to_ingress, sigmets_json_to_ingress,
};
pub use parse::{decode_wx_string, parse_fd_wind_group, parse_raw_metar, parse_visib_m};
pub use schema::{
    AwcAirmet, AwcCloudLayer, AwcHazardType, AwcMetar, AwcPirep, AwcPrecipKind, AwcSigmet, AwcTaf,
    AwcTafForecast, AwcWindTemp, AwcWindTempLevel,
};
