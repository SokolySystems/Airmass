//! Unit and Airmass store ingestion tests for `airmass-awc`.

use airmass_core::{
    EvaluationTime, FlightCategory, MonotonicTime, ProducerInstanceId, SourceEpoch, UtcTime,
    WeatherStore,
};

use crate::{
    AwcPrecipKind, decode_wx_string, metars_json_to_ingress, parse_fd_wind_group, parse_raw_metar,
    parse_visib_m, sigmets_json_to_ingress,
};

#[test]
fn raw_metar_fd_and_visib_parse_cleanly() {
    let m =
        parse_raw_metar("SPECI KDOV 051055Z 25018G28KT 1.5SM +TSRA BKN018CB OVC035 M01/M03 A2978")
            .unwrap();
    assert_eq!(m.icao_id, "KDOV");
    assert_eq!(m.wdir, Some(250));
    assert_eq!(m.wspd, Some(18));
    assert_eq!(m.wgst, Some(28));
    assert_eq!(m.wx_string.as_deref(), Some("+TSRA"));
    assert_eq!(m.ceiling, Some(1_800));
    assert_eq!(
        m.clouds.first().and_then(|c| c.cloud_type.as_deref()),
        Some("CB")
    );
    assert!((m.temp.unwrap() + 1.0).abs() < 1e-9);
    assert!((parse_visib_m(m.visib.as_deref()).unwrap() - 2_414.016).abs() < 1.0);

    let (kind, rate, ts) = decode_wx_string("+TSRA");
    assert_eq!(kind, AwcPrecipKind::Rain);
    assert!(rate > 30.0 && ts);

    let calm = parse_fd_wind_group("9900", 3_000).unwrap();
    assert_eq!(calm.wind_dir_deg, None);
    assert_eq!(calm.wind_speed_kt, 0);
    let jet = parse_fd_wind_group("772452", 34_000).unwrap();
    assert_eq!(jet.wind_dir_deg, Some(270));
    assert_eq!(jet.wind_speed_kt, 124);
    assert_eq!(jet.temp_c, Some(-52.0));
}

#[test]
fn metars_and_sigmets_feed_airmass_store_end_to_end() {
    let obs_s: i64 = 1_765_000_000;
    let now = EvaluationTime::new(
        UtcTime::from_unix_millis((obs_s + 60) * 1_000),
        MonotonicTime::from_micros(60_000_000),
    );
    let metar_json = format!(
        r#"[
          {{"icaoId":"KEWR","lat":40.6925,"lon":-74.1687,"elev":5.5,"obsTime":{obs_s},"visib":"2","clouds":[{{"cover":"BKN","base":800}}],"rawOb":"KEWR 141051Z 27012KT 2SM BR BKN008 04/02 A3002"}},
          {{"icaoId":"KTEB","lat":40.8501,"lon":-74.0608,"elev":2.7,"obsTime":{obs_s},"visib":"10+","clouds":null,"rawOb":"KTEB 141051Z 26008KT 10SM CLR 05/M01 A3003"}}
        ]"#
    );
    let sigmet_json = format!(
        r#"[
          {{"id":"WST-1","hazard":"Convection","validTimeFrom":{},"validTimeTo":{},"base_ft":2000,"top_ft":32000,"polygon":[[40.5,-74.5],[40.5,-73.8],[41.0,-73.8],[41.0,-74.5]]}}
        ]"#,
        obs_s - 600,
        obs_s + 3_600
    );

    let mut store = WeatherStore::new(Default::default(), ProducerInstanceId::new(1)).unwrap();
    let epoch = SourceEpoch::new(1);
    for ing in
        metars_json_to_ingress(metar_json.as_bytes(), "awc", epoch, "https-awc", now).unwrap()
    {
        store.accept(ing, now).unwrap();
    }
    for ing in
        sigmets_json_to_ingress(sigmet_json.as_bytes(), "awc", epoch, "https-awc", now).unwrap()
    {
        store.accept(ing, now).unwrap();
    }

    let handle = store.capture();
    let products = handle.envelope().snapshot().products();
    assert_eq!(products.len(), 3);
    let kewr = products
        .iter()
        .find_map(|p| {
            let val = p.state().available()?.typed_value().as_present()?;
            val.value.text_reports()?.iter().find(|r| {
                r.station_id()
                    .as_present()
                    .is_some_and(|s| s.value.as_str() == "KEWR")
            })
        })
        .unwrap();
    assert_eq!(
        kewr.flight_category().as_present().map(|c| c.value),
        Some(FlightCategory::Ifr)
    );
}
