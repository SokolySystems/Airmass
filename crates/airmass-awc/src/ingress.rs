//! JSON decoders and station-report conversions (`METAR` / `TAF`) into [`WeatherIngress`].

use alloc::{format, string::ToString, vec, vec::Vec};

use airmass_core::{
    AbsenceEvidence, AbsenceReason, AbsentField, Ceiling, DeliveryPath, DurationMillis,
    EvaluationTime, FieldState, FlightCategory, IngressTimeBasis, ProductProvenance,
    QualityEvidence, RawProductIdentity, SourceEpoch, SourceProductRevision, SourceRef, SourceTime,
    SourceTimeKind, StatuteMiles, TextWeatherReport, TimeBasis, TimeEvidence, TimeQuality,
    TimeUncertainty, TimedField, UtcInterval, UtcTime, WeatherIngress, WeatherOrigin,
    WeatherPayload, WeatherProduct, WeatherProductId, WeatherReportTime, WeatherReportType,
    WeatherStationId, WeatherValue,
};
use serde::de::DeserializeOwned;

use crate::{AwcAirmet, AwcError, AwcMetar, AwcPirep, AwcSigmet, AwcTaf, parse::parse_visib_sm};

const DEFAULT_METAR_TTL_MS: u64 = 7_200_000;
const DEFAULT_TAF_TTL_MS: u64 = 21_600_000;
const MIN_METAR_OBSERVE_EPOCH_S: i64 = 1_000_000_000;

/// Parses an AWC `/api/data/metar?format=json` array while dropping null-cloud/malformed rows.
///
/// # Errors
///
/// Returns [`AwcError::Json`] when the top-level payload is not valid JSON.
pub fn parse_metars_json(data: &[u8]) -> Result<Vec<AwcMetar>, AwcError> {
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(data).map_err(|e| AwcError::Json(e.to_string()))?;
    Ok(rows
        .into_iter()
        .filter_map(|mut row| {
            if row.get("clouds").is_some_and(serde_json::Value::is_null) {
                row.as_object_mut()?.remove("clouds");
            }
            serde_json::from_value::<AwcMetar>(row).ok()
        })
        .filter(AwcMetar::has_valid_fields)
        .collect())
}

/// Parses an AWC `/api/data/taf?format=json` array.
///
/// # Errors
///
/// Returns [`AwcError::Json`] when deserialization fails.
pub fn parse_tafs_json(data: &[u8]) -> Result<Vec<AwcTaf>, AwcError> {
    parse_json_slice(data)
}

/// Parses an AWC `/api/data/pirep?format=json` array.
///
/// # Errors
///
/// Returns [`AwcError::Json`] when deserialization fails.
pub fn parse_pireps_json(data: &[u8]) -> Result<Vec<AwcPirep>, AwcError> {
    parse_json_slice(data)
}

/// Parses an AWC `/api/data/sigmet?format=json` array.
///
/// # Errors
///
/// Returns [`AwcError::Json`] when deserialization fails.
pub fn parse_sigmets_json(data: &[u8]) -> Result<Vec<AwcSigmet>, AwcError> {
    parse_json_slice(data)
}

/// Parses an AWC `/api/data/gairmet?format=json` array.
///
/// # Errors
///
/// Returns [`AwcError::Json`] when deserialization fails.
pub fn parse_airmets_json(data: &[u8]) -> Result<Vec<AwcAirmet>, AwcError> {
    parse_json_slice(data)
}

fn parse_json_slice<T: DeserializeOwned>(data: &[u8]) -> Result<Vec<T>, AwcError> {
    serde_json::from_slice(data).map_err(|e| AwcError::Json(e.to_string()))
}

/// Converts a single [`AwcMetar`] into a source-neutral [`WeatherIngress`].
///
/// # Errors
///
/// Returns [`AwcError::InvalidProduct`] when `obs_time` is non-positive or `icao_id` is empty.
pub fn metar_to_ingress(
    metar: &AwcMetar,
    source: &SourceRef,
    delivery_path: &str,
    now: EvaluationTime,
) -> Result<WeatherIngress, AwcError> {
    if metar.icao_id.trim().is_empty() {
        return Err(AwcError::InvalidProduct {
            kind: "METAR",
            field: "icaoId",
        });
    }
    if metar.obs_time <= 0 {
        return Err(AwcError::InvalidProduct {
            kind: "METAR",
            field: "obsTime",
        });
    }
    let issue_utc = UtcTime::from_unix_millis(metar.obs_time.saturating_mul(1_000));
    let end_utc = UtcTime::from_unix_millis(
        metar
            .obs_time
            .saturating_mul(1_000)
            .saturating_add(i64::try_from(DEFAULT_METAR_TTL_MS).unwrap_or(i64::MAX)),
    );
    let prov = build_provenance(source, delivery_path, "awc-metar", &metar.icao_id);
    let time = build_time(now, issue_utc, SourceTimeKind::Observation);
    let report_type = if metar.raw_ob.trim_start().starts_with("SPECI") {
        WeatherReportType::Speci
    } else {
        WeatherReportType::Metar
    };
    let station_id = WeatherStationId::new(metar.icao_id.to_ascii_uppercase());
    let text_report = TextWeatherReport::new(
        present(report_type, time, &prov),
        present(station_id.clone(), time, &prov),
        match extract_raw_report_time(&metar.raw_ob, metar.obs_time) {
            Some(rt) => present(rt, time, &prov),
            None => absent(AbsenceReason::NotObserved, time, &prov),
        },
        TimedField::new(
            metar.raw_ob.clone(),
            time,
            QualityEvidence::Unavailable,
            prov.clone(),
        ),
        match derive_flight_category(metar) {
            Some(cat) => present(cat, time, &prov),
            None => absent(AbsenceReason::NotObserved, time, &prov),
        },
    );
    let payload = TimedField::new(
        WeatherPayload::new("text/x-awc-metar", metar.raw_ob.as_bytes().to_vec()),
        time,
        QualityEvidence::Unavailable,
        prov.clone(),
    );
    let product = WeatherProduct::new(
        payload,
        present(WeatherValue::TextReports(vec![text_report]), time, &prov),
        present(issue_utc, time, &prov),
        present(issue_utc, time, &prov),
        present(UtcInterval::new(issue_utc, end_utc), time, &prov),
        present(DurationMillis::new(DEFAULT_METAR_TTL_MS), time, &prov),
    );
    let pid = WeatherProductId::new(format!("awc:metar:{}", station_id.as_str()));
    let rev = SourceProductRevision::new(u64::try_from(metar.obs_time).unwrap_or(0));
    Ok(WeatherIngress::product(pid, rev, product))
}

/// Converts a single [`AwcTaf`] into a source-neutral [`WeatherIngress`].
///
/// # Errors
///
/// Returns [`AwcError::InvalidProduct`] when `issue_time` or `icao_id` is invalid.
pub fn taf_to_ingress(
    taf: &AwcTaf,
    source: &SourceRef,
    delivery_path: &str,
    now: EvaluationTime,
) -> Result<WeatherIngress, AwcError> {
    if taf.icao_id.trim().is_empty() {
        return Err(AwcError::InvalidProduct {
            kind: "TAF",
            field: "icaoId",
        });
    }
    if taf.issue_time <= 0 {
        return Err(AwcError::InvalidProduct {
            kind: "TAF",
            field: "issueTime",
        });
    }
    let issue_utc = UtcTime::from_unix_millis(taf.issue_time.saturating_mul(1_000));
    let end_s = taf
        .fcsts
        .iter()
        .map(|f| f.time_to)
        .max()
        .filter(|&t| t > taf.issue_time)
        .unwrap_or_else(|| taf.issue_time.saturating_add(21_600));
    let end_utc = UtcTime::from_unix_millis(end_s.saturating_mul(1_000));
    let prov = build_provenance(source, delivery_path, "awc-taf", &taf.icao_id);
    let time = build_time(now, issue_utc, SourceTimeKind::Issue);
    let station_id = WeatherStationId::new(taf.icao_id.to_ascii_uppercase());
    let report_type = if taf.raw_taf.contains("TAF AMD") {
        WeatherReportType::AmendedTaf
    } else {
        WeatherReportType::Taf
    };
    let text_report = TextWeatherReport::new(
        present(report_type, time, &prov),
        present(station_id.clone(), time, &prov),
        match extract_raw_report_time(&taf.raw_taf, taf.issue_time) {
            Some(rt) => present(rt, time, &prov),
            None => absent(AbsenceReason::NotObserved, time, &prov),
        },
        TimedField::new(
            taf.raw_taf.clone(),
            time,
            QualityEvidence::Unavailable,
            prov.clone(),
        ),
        absent(AbsenceReason::NotApplicable, time, &prov),
    );
    let payload = TimedField::new(
        WeatherPayload::new("text/x-awc-taf", taf.raw_taf.as_bytes().to_vec()),
        time,
        QualityEvidence::Unavailable,
        prov.clone(),
    );
    let product = WeatherProduct::new(
        payload,
        present(WeatherValue::TextReports(vec![text_report]), time, &prov),
        present(issue_utc, time, &prov),
        present(issue_utc, time, &prov),
        present(UtcInterval::new(issue_utc, end_utc), time, &prov),
        present(DurationMillis::new(DEFAULT_TAF_TTL_MS), time, &prov),
    );
    let pid = WeatherProductId::new(format!("awc:taf:{}", station_id.as_str()));
    let rev = SourceProductRevision::new(u64::try_from(taf.issue_time).unwrap_or(0));
    Ok(WeatherIngress::product(pid, rev, product))
}

/// Decodes AWC METAR JSON bytes and converts valid records into [`WeatherIngress`].
///
/// # Errors
///
/// Returns [`AwcError::Json`] when the top-level JSON payload cannot be parsed.
pub fn metars_json_to_ingress(
    data: &[u8],
    source_id: &str,
    epoch: SourceEpoch,
    delivery_path: &str,
    now: EvaluationTime,
) -> Result<Vec<WeatherIngress>, AwcError> {
    let source = SourceRef::new(airmass_core::SourceId::new(source_id), epoch);
    let metars = parse_metars_json(data)?;
    Ok(metars
        .iter()
        .filter_map(|m| metar_to_ingress(m, &source, delivery_path, now).ok())
        .collect())
}

fn derive_flight_category(metar: &AwcMetar) -> Option<FlightCategory> {
    let raw = metar.raw_ob.trim();
    if !raw.is_empty() && airmass_core::has_indeterminate_ceiling(raw) {
        return None;
    }
    if metar
        .clouds
        .iter()
        .any(|c| matches!(c.cover.as_str(), "BKN" | "OVC" | "VV") && c.base.is_none())
    {
        return None;
    }
    if !raw.is_empty()
        && let Some(cat) = FlightCategory::from_metar_text(raw)
    {
        return Some(cat);
    }
    let visib = metar.visib.as_deref().and_then(parse_visib_sm)?;
    let miles = miles_from_f64(visib)?;
    let ceiling = match metar.effective_ceiling_ft() {
        Some(ft) if ft >= 0 => Ceiling::Height(u32::try_from(ft).ok()?),
        _ if metar.clouds.iter().any(|c| {
            matches!(
                c.cover.as_str(),
                "CLR" | "SKC" | "NSC" | "NCD" | "CAVOK" | "FEW" | "SCT"
            )
        }) =>
        {
            Ceiling::NoCeiling
        }
        _ => return None,
    };
    Some(FlightCategory::from_conditions(ceiling, miles))
}

fn miles_from_f64(sm: f64) -> Option<StatuteMiles> {
    if !sm.is_finite() || sm < 0.0 {
        return None;
    }
    let hundredths = (sm * 100.0 + 0.5) as u32;
    StatuteMiles::new(hundredths, 100)
}

fn extract_raw_report_time(raw: &str, fallback_utc_s: i64) -> Option<WeatherReportTime> {
    for tok in raw.split_whitespace().take(4) {
        if tok.len() == 7 && tok.ends_with('Z') && tok[..6].chars().all(|c| c.is_ascii_digit()) {
            let day: u8 = tok[..2].parse().ok()?;
            let hour: u8 = tok[2..4].parse().ok()?;
            let minute: u8 = tok[4..6].parse().ok()?;
            if let Some(rt) = WeatherReportTime::new(day, hour, minute) {
                return Some(rt);
            }
        }
    }
    if fallback_utc_s >= MIN_METAR_OBSERVE_EPOCH_S {
        let secs_in_day = fallback_utc_s.rem_euclid(86_400);
        let hour = u8::try_from(secs_in_day / 3_600).ok()?;
        let minute = u8::try_from((secs_in_day % 3_600) / 60).ok()?;
        return WeatherReportTime::new(1, hour, minute);
    }
    None
}

pub(crate) fn build_provenance(
    source: &SourceRef,
    delivery_path: &str,
    namespace: &str,
    id_val: &str,
) -> ProductProvenance {
    ProductProvenance::new(
        source.clone(),
        WeatherOrigin::NetworkProvider,
        DeliveryPath::new(delivery_path),
        Some(RawProductIdentity::new(namespace, id_val)),
    )
}

pub(crate) fn build_time(now: EvaluationTime, utc: UtcTime, kind: SourceTimeKind) -> TimeEvidence {
    TimeEvidence::with_ingress_evidence(
        now.monotonic,
        IngressTimeBasis::LocalIngress,
        TimeUncertainty::Unknown,
        SourceTime::Known {
            value: utc,
            kind,
            basis: TimeBasis::SourceUtc,
            quality: TimeQuality::Coarse,
            uncertainty: TimeUncertainty::Unknown,
        },
    )
}

pub(crate) fn present<T>(value: T, time: TimeEvidence, prov: &ProductProvenance) -> FieldState<T> {
    FieldState::present(TimedField::new(
        value,
        time,
        QualityEvidence::Unavailable,
        prov.clone(),
    ))
}

pub(crate) fn absent<T>(
    reason: AbsenceReason,
    time: TimeEvidence,
    prov: &ProductProvenance,
) -> FieldState<T> {
    FieldState::absent(AbsentField::new(
        reason,
        AbsenceEvidence::Source {
            time,
            quality: QualityEvidence::Unavailable,
            provenance: prov.clone(),
        },
    ))
}
