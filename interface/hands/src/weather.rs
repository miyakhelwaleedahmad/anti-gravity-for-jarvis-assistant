//! `get_weather`, from Open-Meteo, which needs no key (`skills/weather/skill.ts`).

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_base::stop::Stop;
use jarvis_models::talk::Later;
use jarvis_models::wire::Ask;
use jarvis_tools::{Tool, Work};
use serde_json::Value;

use crate::report::{filled, said};
use crate::web::Web;

const LIMIT: Duration = Duration::from_secs(8);

pub struct Weather(pub Web);

impl Tool for Weather {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let place = work.args.get("location").map(|l| said(Some(l))).unwrap_or_default();
            let place = trim(&place);
            if place.is_empty() {
                return Ok("Error: location is required for weather lookup.".into());
            }
            Ok(self.weather(place, work.word("units") == "imperial", &work.stop).await)
        })
    }
}

/// `encodeURIComponent`
fn encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The words for the weather codes of the World Meteorological Organization.
fn sky(code: &Value) -> Option<&'static str> {
    Some(match code.as_f64()? as i64 {
        0 => "Clear sky",
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 => "Foggy",
        48 => "Icy fog",
        51 => "Light drizzle",
        53 => "Moderate drizzle",
        55 => "Dense drizzle",
        61 => "Slight rain",
        63 => "Moderate rain",
        65 => "Heavy rain",
        71 => "Slight snow",
        73 => "Moderate snow",
        75 => "Heavy snow",
        77 => "Snow grains",
        80 => "Slight showers",
        81 => "Moderate showers",
        82 => "Violent showers",
        85 => "Slight snow showers",
        86 => "Heavy snow showers",
        95 => "Thunderstorm",
        96 => "Thunderstorm with hail",
        99 => "Thunderstorm with heavy hail",
        _ => return None,
    })
}

impl Weather {
    /// The status, and the answer as data when it is a good one.
    async fn get(&self, url: String, stop: &Stop) -> Result<Result<Value, u16>, String> {
        let ask = Ask {
            url,
            headers: Vec::new(),
            body: None,
        };
        let answer = self.0.ask(ask, LIMIT, stop).await?;
        if !answer.is_good() {
            return Ok(Err(answer.status));
        }
        match stop.within(LIMIT, "the server", answer.json()).await {
            Ok(Ok(data)) => Ok(Ok(data)),
            Ok(Err(fault)) => Err(fault.to_string()),
            Err(fault) => Err(fault.to_string()),
        }
    }

    async fn weather(&self, place: &str, imperial: bool, stop: &Stop) -> String {
        let search = "https://geocoding-api.open-meteo.com/v1/search";
        let url = format!("{search}?name={}&count=1&language=en&format=json", encoded(place));
        let found = match self.get(url, stop).await {
            Ok(found) => found.unwrap_or_default(),
            Err(_) => return format!("Error: Could not reach geocoding service for \"{place}\"."),
        };
        let spot = &found["results"][0];
        if spot.is_null() {
            return format!("Error: Could not find location \"{place}\". Please check the spelling.");
        }
        let (units, degree, wind, wind_unit) = if imperial {
            ("fahrenheit", "°F", "mph", "mph")
        } else {
            ("celsius", "°C", "kmh", "km/h")
        };
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}\
             &current=temperature_2m,relative_humidity_2m,wind_speed_10m,weather_code,apparent_temperature\
             &daily=temperature_2m_max,temperature_2m_min,weather_code&temperature_unit={units}\
             &wind_speed_unit={wind}&forecast_days=3&timezone=auto",
            said(spot.get("latitude")),
            said(spot.get("longitude"))
        );
        let answer = match self.get(url, stop).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(status)) => return format!("Error: Weather API returned {status}"),
            Err(why) => return format!("Error: Could not fetch weather data — {why}"),
        };
        let name = filled(spot, "name").unwrap_or(place);
        let now = &answer["current"];
        if !now.is_object() {
            return format!("Error: No weather data returned for {name}.");
        }
        let value = |name: &str| said(now.get(name));
        let country = filled(spot, "country")
            .map(|country| format!(", {country}"))
            .unwrap_or_default();
        let mut text = format!(
            "🌍 Weather for {name}{country}:\n  Condition:    {}\n  Temperature:  {}{degree} (feels like {}{degree})\n  \
             Humidity:     {}%\n  Wind:         {} {wind_unit}",
            sky(&now["weather_code"]).unwrap_or("Unknown"),
            value("temperature_2m"),
            value("apparent_temperature"),
            value("relative_humidity_2m"),
            value("wind_speed_10m"),
        );
        let daily = &answer["daily"];
        let (low, high) = (&daily["temperature_2m_min"], &daily["temperature_2m_max"]);
        if low.is_array() && high.is_array() {
            text.push_str("\n\n📅 3-Day Forecast:");
            let days = daily["time"].as_array().into_iter().flatten().take(3).enumerate();
            for (i, day) in days {
                let _ = write!(
                    text,
                    "\n  {}: {}{degree} – {}{degree}  {}",
                    said(Some(day)),
                    said(low.get(i)),
                    said(high.get(i)),
                    sky(&daily["weather_code"][i]).unwrap_or_default()
                );
            }
        }
        text
    }
}
