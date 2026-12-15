//! Stateless text parsers for visibility, `wxString`, Winds Aloft (`FD`), and raw METARs.

use alloc::{borrow::ToOwned, format, vec::Vec};

use crate::{AwcCloudLayer, AwcError, AwcMetar, AwcPrecipKind, AwcWindTempLevel};

const METRES_PER_STATUTE_MILE: f64 = 1_609.344;

/// Parses visibility from an AWC METAR string (e.g. `"10+"`, `"1.5"`, `"0.25"`) in metres.
#[must_use]
pub fn parse_visib_m(visib: Option<&str>) -> Option<f64> {
    let sm = parse_visib_sm(visib?)?;
    Some((sm * METRES_PER_STATUTE_MILE).clamp(50.0, 100_000.0))
}

pub(crate) fn parse_visib_sm(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clean = trimmed
        .trim_end_matches("SM")
        .trim()
        .trim_start_matches(['M', 'P'])
        .trim_end_matches('+')
        .trim();
    if clean.is_empty() {
        return None;
    }
    let mut parts = clean.split_ascii_whitespace();
    let first = parts.next()?;
    if let Some(second) = parts.next() {
        if parts.next().is_some() {
            return None;
        }
        let whole: f64 = first.parse().ok()?;
        let (num_s, den_s) = second.split_once('/')?;
        let n: f64 = num_s.parse().ok()?;
        let d: f64 = den_s.parse().ok()?;
        return (whole >= 0.0 && d > 0.0).then_some(whole + n / d);
    }
    if let Some((num, den)) = clean.split_once('/') {
        let n: f64 = num.trim().parse().ok()?;
        let d: f64 = den.trim().parse().ok()?;
        (d > 0.0).then_some(n / d)
    } else {
        clean.parse::<f64>().ok()
    }
}

/// Interprets an AWC `wxString` contraction (`-RA`, `+TSRA`, `FZRA`, `SN`, `FG`, etc.)
/// into `(AwcPrecipKind, rate_mm_h, thunderstorm)`.
#[must_use]
pub fn decode_wx_string(wx: &str) -> (AwcPrecipKind, f64, bool) {
    let u = wx.to_ascii_uppercase();
    let ts = u.contains("TS");
    let heavy = u.starts_with('+') || u.contains(" +");
    let light = u.starts_with('-') || u.contains(" -");
    let mult = if heavy {
        2.5
    } else if light {
        0.4
    } else {
        1.0
    };
    if u.contains("GR") || u.contains("GS") {
        return (AwcPrecipKind::Hail, 18.0 * mult, true);
    }
    if u.contains("FZRA") {
        return (AwcPrecipKind::FreezingRain, 5.5 * mult, ts);
    }
    if u.contains("FZDZ") {
        return (AwcPrecipKind::FreezingDrizzle, 1.5 * mult, ts);
    }
    if u.contains("PL") {
        return (AwcPrecipKind::IcePellets, 4.0 * mult, ts);
    }
    if u.contains("SN") {
        return (AwcPrecipKind::Snow, 3.0 * mult, ts);
    }
    if u.contains("RA") {
        let base = if ts { 22.0 } else { 6.0 };
        return (AwcPrecipKind::Rain, base * mult, ts);
    }
    if u.contains("DZ") {
        return (AwcPrecipKind::Drizzle, 1.2 * mult, ts);
    }
    if u.contains("DU") || u.contains("SA") || u.contains("SS") || u.contains("DS") {
        return (AwcPrecipKind::Dust, 2.0 * mult, false);
    }
    (AwcPrecipKind::None, 0.0, ts)
}

/// Parses an FD/FB Winds Aloft encoded group (`9900`, `2725-05`, `731960` -> 230° 119 kt -60 °C).
///
/// # Errors
///
/// Returns [`AwcError::Parse`] when the group length or digits are invalid.
pub fn parse_fd_wind_group(group: &str, altitude_ft: i32) -> Result<AwcWindTempLevel, AwcError> {
    let s = group.trim();
    if s.len() < 4 {
        return Err(AwcError::Parse {
            kind: "FD",
            detail: format!("group '{s}' too short"),
        });
    }
    let dd_str = s.get(0..2).ok_or_else(|| AwcError::Parse {
        kind: "FD",
        detail: "missing direction digits".into(),
    })?;
    let ff_str = s.get(2..4).ok_or_else(|| AwcError::Parse {
        kind: "FD",
        detail: "missing speed digits".into(),
    })?;
    let dd: u16 = dd_str.parse().map_err(|_| AwcError::Parse {
        kind: "FD",
        detail: format!("invalid direction '{dd_str}'"),
    })?;
    let ff: u16 = ff_str.parse().map_err(|_| AwcError::Parse {
        kind: "FD",
        detail: format!("invalid speed '{ff_str}'"),
    })?;
    let (wind_dir_deg, wind_speed_kt) = if dd == 99 && ff == 0 {
        (None, 0)
    } else if dd >= 51 {
        (Some((dd - 50) * 10), ff.saturating_add(100))
    } else {
        (Some(dd * 10), ff)
    };
    let temp_c = match s.get(4..) {
        Some(rest) if !rest.is_empty() => {
            let val: f64 = rest.parse().map_err(|_| AwcError::Parse {
                kind: "FD",
                detail: format!("invalid temp '{rest}'"),
            })?;
            Some(if altitude_ft > 24_000 && !rest.starts_with(['+', '-']) {
                -val
            } else {
                val
            })
        }
        _ => None,
    };
    Ok(AwcWindTempLevel {
        altitude_ft,
        wind_dir_deg,
        wind_speed_kt,
        temp_c,
    })
}

/// Parses a standard ICAO/US METAR/SPECI text string into an [`AwcMetar`].
///
/// # Errors
///
/// Returns [`AwcError::Parse`] when the text lacks a valid 4-character ICAO identifier.
pub fn parse_raw_metar(raw: &str) -> Result<AwcMetar, AwcError> {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let mut idx = 0_usize;
    if matches!(tokens.get(idx).copied(), Some("METAR" | "SPECI")) {
        idx = idx.wrapping_add(1);
    }
    let icao = tokens
        .get(idx)
        .copied()
        .filter(|t| t.len() == 4 && t.chars().all(|c| c.is_ascii_alphanumeric()))
        .ok_or_else(|| AwcError::Parse {
            kind: "METAR",
            detail: "missing 4-character ICAO station identifier".into(),
        })?;
    let mut metar = blank_metar(icao, raw);
    let mut previous: Option<&str> = None;
    for &tok in tokens.get(idx.wrapping_add(1)..).unwrap_or(&[]) {
        if tok == "RMK" {
            break;
        }
        apply_metar_token(tok, previous, &mut metar);
        previous = Some(tok);
    }
    metar.ceiling = metar
        .clouds
        .iter()
        .filter(|c| matches!(c.cover.as_str(), "BKN" | "OVC" | "VV"))
        .filter_map(|c| c.base)
        .min();
    Ok(metar)
}

fn blank_metar(icao: &str, raw: &str) -> AwcMetar {
    AwcMetar {
        icao_id: icao.to_ascii_uppercase(),
        lat: 0.0,
        lon: 0.0,
        elev: 0.0,
        obs_time: 0,
        temp: None,
        dewp: None,
        wdir: None,
        wspd: None,
        wgst: None,
        visib: None,
        altim: None,
        slp: None,
        wx_string: None,
        clouds: Vec::new(),
        ceiling: None,
        raw_ob: raw.trim().to_owned(),
    }
}

fn apply_metar_token(tok: &str, previous: Option<&str>, m: &mut AwcMetar) {
    if tok == "CAVOK" {
        m.visib = Some("10+".to_owned());
        m.clouds.clear();
        m.clouds.push(AwcCloudLayer {
            cover: "CLR".to_owned(),
            base: None,
            cloud_type: None,
        });
        return;
    }
    if tok.ends_with("KT") || tok.ends_with("MPS") {
        parse_wind_token(tok, m);
        return;
    }
    if let Some(sm) = tok.strip_suffix("SM") {
        let combined = if sm.contains('/')
            && let Some(prev) =
                previous.filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        {
            format!("{prev} {sm}")
        } else {
            sm.to_owned()
        };
        m.visib = Some(combined);
        return;
    }
    if tok.len() == 4 && tok.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(meters) = tok.parse::<f64>() {
            let sm = (meters / METRES_PER_STATUTE_MILE).min(10.0);
            m.visib = Some(if meters >= 9_999.0 {
                "10+".to_owned()
            } else {
                format!("{sm:.2}")
            });
        }
        return;
    }
    if let Some(alt) = parse_altimeter_token(tok) {
        m.altim = Some(alt);
        return;
    }
    if let Some((t, td)) = parse_temp_dewp_token(tok) {
        m.temp = Some(t);
        m.dewp = Some(td);
        return;
    }
    if let Some(layer) = parse_cloud_token(tok) {
        m.clouds.push(layer);
        return;
    }
    if is_wx_token(tok) {
        match &mut m.wx_string {
            Some(existing) => {
                existing.push(' ');
                existing.push_str(tok);
            }
            None => m.wx_string = Some(tok.to_owned()),
        }
    }
}

fn parse_wind_token(tok: &str, m: &mut AwcMetar) {
    let is_mps = tok.ends_with("MPS");
    let core = tok.trim_end_matches("KT").trim_end_matches("MPS");
    let (main, gust_str) = match core.split_once('G') {
        Some((a, b)) => (a, Some(b)),
        None => (core, None),
    };
    if main.len() < 5 {
        return;
    }
    let dir_s = main.get(0..3).unwrap_or("");
    let spd_s = main.get(3..).unwrap_or("");
    m.wdir = if dir_s == "VRB" {
        None
    } else {
        dir_s.parse::<u16>().ok()
    };
    let to_kt = |v: f64| -> u16 {
        let knots = if is_mps { v * 1.943_844 } else { v };
        if knots <= 0.0 {
            0
        } else {
            (knots + 0.5) as u16
        }
    };
    if let Ok(spd) = spd_s.parse::<f64>() {
        m.wspd = Some(to_kt(spd));
    }
    if let Some(gs) = gust_str {
        if let Ok(g) = gs.parse::<f64>() {
            m.wgst = Some(to_kt(g));
        }
    }
}

fn parse_altimeter_token(tok: &str) -> Option<f64> {
    if let Some(rest) = tok.strip_prefix('A') {
        if rest.len() == 4 {
            let inhg = rest.parse::<f64>().ok()? / 100.0;
            return Some(inhg * 33.863_886_666_7);
        }
    }
    if let Some(rest) = tok.strip_prefix('Q') {
        if rest.len() == 4 {
            return rest.parse::<f64>().ok();
        }
    }
    None
}

fn parse_temp_dewp_token(tok: &str) -> Option<(f64, f64)> {
    let (a, b) = tok.split_once('/')?;
    let parse_c = |s: &str| -> Option<f64> {
        if let Some(rest) = s.strip_prefix('M') {
            rest.parse::<f64>().ok().map(|v| -v)
        } else {
            s.parse::<f64>().ok()
        }
    };
    Some((parse_c(a)?, parse_c(b)?))
}

fn parse_cloud_token(tok: &str) -> Option<AwcCloudLayer> {
    if matches!(tok, "CLR" | "SKC" | "NSC" | "NCD") {
        return Some(AwcCloudLayer {
            cover: tok.to_owned(),
            base: None,
            cloud_type: None,
        });
    }
    for prefix in ["FEW", "SCT", "BKN", "OVC", "VV"] {
        if let Some(rest) = tok.strip_prefix(prefix) {
            let digits = rest.get(0..3)?;
            if digits == "///" {
                let suffix = rest.get(3..).filter(|s| !s.is_empty()).map(str::to_owned);
                return Some(AwcCloudLayer {
                    cover: prefix.to_owned(),
                    base: None,
                    cloud_type: suffix,
                });
            }
            let hundreds: i32 = digits.parse().ok()?;
            let suffix = rest.get(3..).filter(|s| !s.is_empty()).map(str::to_owned);
            return Some(AwcCloudLayer {
                cover: prefix.to_owned(),
                base: Some(hundreds.saturating_mul(100)),
                cloud_type: suffix,
            });
        }
    }
    None
}

fn is_wx_token(tok: &str) -> bool {
    const CODES: [&str; 14] = [
        "TS", "FZ", "SH", "RA", "DZ", "SN", "PL", "GR", "GS", "BR", "FG", "HZ", "DU", "SQ",
    ];
    let stripped = tok.trim_start_matches(['+', '-']);
    !stripped.is_empty() && stripped.len() <= 8 && CODES.iter().any(|code| stripped.contains(code))
}
