use crate::route_safety::{Point, Reply, Send, norm, ship_position, sub};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tauri::{Manager, WebviewWindow};

/// Clear room required around a new Home, and the shortest cast back to it.
const CLEAR_ROOM: f64 = 10_000.;
const LANDMARK_RANGE: u64 = 500_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Home {
    solar_system_id: u64,
    position: Point,
    landmark: Option<Landmark>,
}

/// The pilot's nearest structure when Home was saved. The item ID is its stable assembly ID.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Landmark {
    item_id: String,
    name: String,
    distance: f64,
}

pub fn file(window: &WebviewWindow) -> Result<PathBuf, String> {
    window
        .path()
        .app_data_dir()
        .map(|folder| folder.join("home.json"))
        .map_err(|error| error.to_string())
}

pub fn load(path: &Path) -> Result<Option<Home>, String> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| "The saved Home is unreadable. Set Home again.".to_owned()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Could not read the saved Home: {error}")),
    }
}

pub fn save(path: &Path, home: &Home) -> Result<(), String> {
    let write = || {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        // Replace in one step so an interrupted save keeps the previous Home.
        let draft = path.with_extension("json.tmp");
        fs::write(&draft, serde_json::to_vec_pretty(home)?)?;
        fs::rename(draft, path)
    };
    write().map_err(|error| format!("Could not save Home: {error}"))
}

fn text_id(id: &Value) -> Option<String> {
    id.as_str()
        .map(str::to_owned)
        .or_else(|| id.as_u64().map(|id| id.to_string()))
}

/// Reads the ship's present location as a Home, provided it is settled in open space.
pub fn here(send: Send) -> Result<Home, String> {
    let ship = send("get_ship_state", json!({}))?;
    if ship["in_space"] != true
        || ship["berthed"] == true
        || send("get_dock_status", json!({}))?["docked"] == true
    {
        return Err("Undock and fly to a clear spot before setting Home.".to_owned());
    }
    if ship["speed"].as_f64().is_none_or(|speed| speed >= 1.) {
        return Err("Stop the ship before setting Home.".to_owned());
    }
    let solar_system_id = ship["solar_system_id"]
        .as_u64()
        .ok_or("The current system is unavailable.")?;
    let position = ship_position(send)?;
    let own = text_id(&ship["ball_id"]);
    let others = |arguments| -> Result<Vec<Value>, String> {
        let scan = send("list_nearby", arguments)?;
        let objects = scan["objects"]
            .as_array()
            .ok_or("Ghost Protocol returned no nearby object list.")?;
        Ok(objects
            .iter()
            .filter(|object| text_id(&object["ball_id"]) != own)
            .cloned()
            .collect())
    };
    if !others(json!({"distance": CLEAR_ROOM}))?.is_empty() {
        return Err("Home needs 10 km of clear space around the ship.".to_owned());
    }
    // Nearby results arrive nearest first.
    let landmark = others(json!({"mine": true, "distance": LANDMARK_RANGE}))?
        .iter()
        .find_map(|object| {
            Some(Landmark {
                item_id: text_id(&object["item_id"])?,
                name: object["name"].as_str()?.to_owned(),
                distance: object["distance"].as_f64()?,
            })
        });
    Ok(Home {
        solar_system_id,
        position,
        landmark,
    })
}

impl Home {
    fn range(&self, ship: &Value) -> Result<f64, &'static str> {
        if ship["solar_system_id"].as_u64() != Some(self.solar_system_id) {
            return Err("elsewhere");
        }
        let position = crate::route_safety::vector(&ship["position"]).ok_or("unresolved")?;
        Ok(norm(sub(self.position, position)))
    }

    /// Home's position, provided the ship is there to begin a round trip.
    pub fn start(&self, ship: &Value) -> Result<Point, String> {
        match self.range(ship) {
            Ok(range) if range < CLEAR_ROOM => Ok(self.position),
            _ => Err("Start at Home, so the return can be checked.".to_owned()),
        }
    }

    /// Home's position, provided the ship is in the same system.
    pub fn position_in(&self, ship: &Value) -> Result<Point, String> {
        match self.range(ship) {
            Ok(_) => Ok(self.position),
            Err(_) => Err("Home is not in this system.".to_owned()),
        }
    }

    /// The point to cast to, checked against the ship's current system and position.
    pub fn destination(&self, ship: &Value) -> Result<Point, String> {
        match self.range(ship) {
            Err("elsewhere") => Err("Home is in a different system.".to_owned()),
            Err(_) => Err("Ship position is unavailable.".to_owned()),
            Ok(range) if range < CLEAR_ROOM => Err("The ship is already at Home.".to_owned()),
            Ok(_) => Ok(self.position),
        }
    }
}

/// Home as the overlay shows it: unset, unreadable, elsewhere, unresolved, here or ready.
pub fn status(home: &Result<Option<Home>, String>, ship: &Value) -> Value {
    let home = match home {
        Ok(Some(home)) => home,
        Ok(None) => return json!({"state": "unset"}),
        Err(error) => return json!({"state": "unreadable", "error": error}),
    };
    let range = home.range(ship);
    json!({
        "state": match range {
            Err(state) => state,
            Ok(range) if range < CLEAR_ROOM => "here",
            Ok(_) => "ready",
        },
        "distance": range.ok(),
        "landmark": home.landmark,
    })
}

pub fn set(send: Send, path: &Path) -> Reply {
    let home = here(send)?;
    save(path, &home)?;
    Ok(json!({"landmark": home.landmark}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ship(system: u64, x: f64) -> Value {
        json!({
            "in_space": true, "berthed": false, "speed": 0., "ball_id": "9",
            "solar_system_id": system, "position": [x, 0., 0.]
        })
    }

    fn game(speed: f64, close: Value) -> impl Fn(&str, Value) -> Reply {
        move |name, args| match name {
            "get_ship_state" => {
                let mut ship = ship(7, 2e12);
                ship["speed"] = json!(speed);
                Ok(ship)
            }
            "get_dock_status" => Ok(json!({"docked": false})),
            "list_nearby" if args["mine"] == true => Ok(json!({"objects": [
                {"ball_id": "9", "item_id": 5, "name": "Ship", "distance": 0.},
                {"ball_id": "41", "item_id": 1000001838362_u64,
                 "name": "The Rusty Thruster", "distance": 250_888.}
            ]})),
            "list_nearby" => Ok(json!({"objects": close})),
            _ => panic!("Unexpected command {name}"),
        }
    }

    #[test]
    fn home_survives_a_restart_and_resolves_by_system_and_range() {
        let home = here(&game(0., json!([{"ball_id": "9", "distance": 0.}]))).unwrap();
        assert_eq!(home.landmark.as_ref().unwrap().item_id, "1000001838362");

        let folder = std::env::temp_dir().join(format!("straylight-home-{}", std::process::id()));
        let path = folder.join("home.json");
        assert_eq!(load(&path), Ok(None));
        save(&path, &home).unwrap();
        let saved = load(&path);
        fs::write(&path, "{").unwrap();
        let damaged = load(&path);
        fs::remove_dir_all(folder).unwrap();
        assert_eq!(saved, Ok(Some(home.clone())));
        assert!(damaged.is_err());

        let state = |ship: &Value| status(&saved, ship)["state"].clone();
        assert_eq!(status(&Ok(None), &ship(1, 0.))["state"], "unset");
        assert_eq!(status(&damaged, &ship(1, 0.))["state"], "unreadable");
        assert_eq!(state(&ship(1, 0.)), "elsewhere");
        assert_eq!(state(&json!({"solar_system_id": 7})), "unresolved");
        assert_eq!(state(&ship(7, 2e12 + 500.)), "here");
        assert_eq!(state(&ship(7, 0.)), "ready");
        assert_eq!(home.destination(&ship(7, 0.)), Ok([2e12, 0., 0.]));
        assert!(home.destination(&ship(1, 0.)).is_err());
    }

    #[test]
    fn home_needs_a_settled_ship_and_clear_space() {
        assert!(
            here(&game(12., json!([])))
                .unwrap_err()
                .starts_with("Stop the ship")
        );
        assert!(
            here(&game(0., json!([{"ball_id": "77", "distance": 4_000.}])))
                .unwrap_err()
                .contains("clear space")
        );
    }
}
