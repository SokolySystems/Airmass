//! Advisory ingress conversions (`SIGMET` / `G-AIRMET`) for AWC records.

use alloc::{format, vec, vec::Vec};

use airmass_core::{
    AbsenceReason, AdvisoryAltitude, AdvisoryAltitudeBand, AdvisoryAltitudeReference,
    AdvisoryGeometry, AdvisoryPolygon, AdvisoryPosition, AdvisoryRing, AdvisoryValidity,
    DurationMillis, EvaluationTime, QualityEvidence, SourceEpoch, SourceProductRevision, SourceRef,
    SourceTimeKind, TimedField, UtcInterval, UtcTime, WeatherAdvisory, WeatherAdvisoryId,
    WeatherAdvisoryType, WeatherIngress, WeatherPayload, WeatherProduct, WeatherProductId,
    WeatherValue,
};

use crate::ingress::{
    absent, build_provenance, build_time, parse_airmets_json, parse_sigmets_json, present,
};
use crate::{AwcAirmet, AwcError, AwcHazardType, AwcSigmet};

/// Converts one [`AwcSigmet`] into a source-neutral [`WeatherIngress`].
///
/// # Errors
///
/// Returns [`AwcError`] when validity bounds or polygon geometry are invalid.
pub fn sigmet_to_ingress(
    sigmet: &AwcSigmet,
    source: &SourceRef,
    delivery_path: &str,
    now: EvaluationTime,
) -> Result<WeatherIngress, AwcError> {
    let adv_type = match sigmet.hazard {
        AwcHazardType::Convection => WeatherAdvisoryType::ConvectiveSigmet,
        _ => WeatherAdvisoryType::Sigmet,
    };
    advisory_to_ingress(
        AdvisorySpec {
            kind_label: "SIGMET",
            product_prefix: "awc:sigmet",
            raw_namespace: "awc-sigmet",
            id: &sigmet.id,
            advisory_type: adv_type,
            valid_from_s: sigmet.valid_from,
            valid_to_s: sigmet.valid_to,
            base_ft: sigmet.base_ft,
            top_ft: sigmet.top_ft,
            polygon: &sigmet.polygon,
        },
        source,
        delivery_path,
        now,
    )
}

/// Converts one [`AwcAirmet`] into a source-neutral [`WeatherIngress`].
///
/// # Errors
///
/// Returns [`AwcError`] when validity bounds or polygon geometry are invalid.
pub fn airmet_to_ingress(
    airmet: &AwcAirmet,
    source: &SourceRef,
    delivery_path: &str,
    now: EvaluationTime,
) -> Result<WeatherIngress, AwcError> {
    let duration_s = if airmet.duration_s > 0 {
        airmet.duration_s
    } else {
        10_800
    };
    advisory_to_ingress(
        AdvisorySpec {
            kind_label: "G-AIRMET",
            product_prefix: "awc:gairmet",
            raw_namespace: "awc-gairmet",
            id: &airmet.tag,
            advisory_type: WeatherAdvisoryType::GAirmet,
            valid_from_s: airmet.valid_time,
            valid_to_s: airmet.valid_time.saturating_add(duration_s),
            base_ft: airmet.base_ft,
            top_ft: airmet.top_ft,
            polygon: &airmet.polygon,
        },
        source,
        delivery_path,
        now,
    )
}

/// Decodes AWC SIGMET JSON bytes and converts valid records into [`WeatherIngress`].
///
/// # Errors
///
/// Returns [`AwcError::Json`] when the JSON payload cannot be parsed.
pub fn sigmets_json_to_ingress(
    data: &[u8],
    source_id: &str,
    epoch: SourceEpoch,
    delivery_path: &str,
    now: EvaluationTime,
) -> Result<Vec<WeatherIngress>, AwcError> {
    let source = SourceRef::new(airmass_core::SourceId::new(source_id), epoch);
    let rows = parse_sigmets_json(data)?;
    Ok(rows
        .iter()
        .filter_map(|s| sigmet_to_ingress(s, &source, delivery_path, now).ok())
        .collect())
}

/// Decodes AWC G-AIRMET JSON bytes and converts valid records into [`WeatherIngress`].
///
/// # Errors
///
/// Returns [`AwcError::Json`] when the JSON payload cannot be parsed.
pub fn airmets_json_to_ingress(
    data: &[u8],
    source_id: &str,
    epoch: SourceEpoch,
    delivery_path: &str,
    now: EvaluationTime,
) -> Result<Vec<WeatherIngress>, AwcError> {
    let source = SourceRef::new(airmass_core::SourceId::new(source_id), epoch);
    let rows = parse_airmets_json(data)?;
    Ok(rows
        .iter()
        .filter_map(|a| airmet_to_ingress(a, &source, delivery_path, now).ok())
        .collect())
}

struct AdvisorySpec<'a> {
    kind_label: &'static str,
    product_prefix: &'static str,
    raw_namespace: &'static str,
    id: &'a str,
    advisory_type: WeatherAdvisoryType,
    valid_from_s: i64,
    valid_to_s: i64,
    base_ft: i32,
    top_ft: i32,
    polygon: &'a [(f64, f64)],
}

fn advisory_to_ingress(
    spec: AdvisorySpec<'_>,
    source: &SourceRef,
    delivery_path: &str,
    now: EvaluationTime,
) -> Result<WeatherIngress, AwcError> {
    if spec.id.trim().is_empty() {
        return Err(AwcError::InvalidProduct {
            kind: spec.kind_label,
            field: "id",
        });
    }
    if spec.valid_from_s <= 0 || spec.valid_to_s <= spec.valid_from_s {
        return Err(AwcError::InvalidProduct {
            kind: spec.kind_label,
            field: "validTime",
        });
    }
    let start_utc = UtcTime::from_unix_millis(spec.valid_from_s.saturating_mul(1_000));
    let end_utc = UtcTime::from_unix_millis(spec.valid_to_s.saturating_mul(1_000));
    let interval = UtcInterval::new(start_utc, end_utc);
    let ring = build_closed_ring(spec.polygon)?;
    let geometry = AdvisoryGeometry::Polygon(AdvisoryPolygon::new(vec![ring])?);
    let band = if spec.base_ft >= 0 && spec.top_ft >= spec.base_ft {
        Some(AdvisoryAltitudeBand::new(
            AdvisoryAltitude::new(
                u32::try_from(spec.base_ft).unwrap_or(0),
                AdvisoryAltitudeReference::MeanSeaLevel,
            ),
            AdvisoryAltitude::new(
                u32::try_from(spec.top_ft).unwrap_or(0),
                AdvisoryAltitudeReference::MeanSeaLevel,
            ),
        )?)
    } else {
        None
    };

    let prov = build_provenance(source, delivery_path, spec.raw_namespace, spec.id);
    let time = build_time(now, start_utc, SourceTimeKind::Product);
    let advisory = WeatherAdvisory::new(
        present(WeatherAdvisoryId::new(spec.id), time, &prov),
        present(spec.advisory_type, time, &prov),
        present(AdvisoryValidity::Period(interval), time, &prov),
        present(geometry, time, &prov),
        absent(AbsenceReason::NotApplicable, time, &prov),
        match band {
            Some(b) => present(b, time, &prov),
            None => absent(AbsenceReason::NotObserved, time, &prov),
        },
    );
    let max_age_ms = u64::try_from(spec.valid_to_s.saturating_sub(spec.valid_from_s))
        .unwrap_or(10_800)
        .saturating_mul(1_000);
    let summary = format!(
        "{}:{}:{}-{}",
        spec.id, spec.valid_from_s, spec.base_ft, spec.top_ft
    );
    let payload = TimedField::new(
        WeatherPayload::new("text/x-awc-advisory", summary.into_bytes()),
        time,
        QualityEvidence::Unavailable,
        prov.clone(),
    );
    let product = WeatherProduct::new(
        payload,
        present(WeatherValue::Advisories(vec![advisory]), time, &prov),
        present(start_utc, time, &prov),
        present(start_utc, time, &prov),
        present(interval, time, &prov),
        present(DurationMillis::new(max_age_ms), time, &prov),
    );
    let pid = WeatherProductId::new(format!("{}:{}", spec.product_prefix, spec.id));
    let rev = SourceProductRevision::new(u64::try_from(spec.valid_from_s).unwrap_or(0));
    Ok(WeatherIngress::product(pid, rev, product))
}

fn build_closed_ring(points: &[(f64, f64)]) -> Result<AdvisoryRing, AwcError> {
    let mut positions = Vec::with_capacity(points.len().saturating_add(1));
    for &(lat, lon) in points {
        positions.push(AdvisoryPosition::new(
            round_microdegrees(lat),
            round_microdegrees(lon),
        )?);
    }
    if let (Some(&first), Some(&last)) = (positions.first(), positions.last()) {
        if first != last {
            positions.push(first);
        }
    }
    Ok(AdvisoryRing::new(positions)?)
}

fn round_microdegrees(deg: f64) -> i32 {
    let scaled = deg * 1_000_000.0;
    if scaled >= 0.0 {
        (scaled + 0.5) as i32
    } else {
        (scaled - 0.5) as i32
    }
}
