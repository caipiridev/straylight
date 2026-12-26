//! The pilot and ship this copy is set up for. They stay on this computer, in `pilot.json` in the
//! app data folder, so that they never end up in the source code.
use serde::Deserialize;
use serde_json::Value;
use std::{fs, io::ErrorKind, path::Path, sync::OnceLock};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pilot {
    character: Option<String>,
    /// The item ID of the ship that the measured Leap distances and docking apply to.
    ship: Option<u64>,
}

static PILOT: OnceLock<Pilot> = OnceLock::new();

fn read(path: &Path) -> Result<Pilot, String> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(|error| error.to_string()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Pilot::default()),
        Err(error) => Err(error.to_string()),
    }
}

/// Reads the settings once, at the start.
pub fn load(path: &Path) {
    let pilot = read(path).unwrap_or_else(|error| {
        eprintln!("Could not read {}: {error}", path.display());
        Pilot::default()
    });
    let _ = PILOT.set(pilot);
}

/// The character to connect as. Without one, Ghost Protocol picks the running client.
pub fn character() -> Option<&'static str> {
    PILOT.get()?.character.as_deref()
}

#[cfg(test)]
pub const TEST_SHIP: u64 = 1_000_000_000_001;

/// Whether the measured flight behavior applies to this ship.
pub fn calibrated(ship: &Value) -> bool {
    let known = PILOT.get().and_then(|pilot| pilot.ship);
    #[cfg(test)]
    let known = known.or(Some(TEST_SHIP));
    known.is_some_and(|known| ship["ship_item_id"] == known)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_are_optional() {
        let folder = std::env::temp_dir().join(format!("straylight-pilot-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("pilot.json");
        assert!(read(&file).unwrap().character.is_none());
        fs::write(&file, r#"{"character": "Case", "ship": 5}"#).unwrap();
        let pilot = read(&file).unwrap();
        assert_eq!(
            (pilot.character.as_deref(), pilot.ship),
            (Some("Case"), Some(5))
        );
        fs::write(&file, "{").unwrap();
        assert!(read(&file).is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_the_measured_ship_counts() {
        assert!(calibrated(&json!({"ship_item_id": TEST_SHIP})));
        assert!(!calibrated(&json!({"ship_item_id": 2})));
        assert!(!calibrated(&json!({})));
    }
}
