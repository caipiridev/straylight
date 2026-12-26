//! The pilot's own record of asteroids by site, kept on this computer only.
use crate::{
    ghost_protocol::call,
    home,
    route_safety::{Send, is_hostile},
};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::WebviewWindow;

/// A site counts as the ship's place when it is this close.
const AT_SITE: f64 = 1_000_000.;
const REACH: f64 = 300_000.;

pub struct Survey(Connection);

fn problem(error: rusqlite::Error) -> String {
    format!("The survey could not be used: {error}")
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() as i64)
}

/// How many asteroids of each kind a nearby scan holds.
pub fn count(objects: &[Value]) -> HashMap<String, i64> {
    let mut rocks = HashMap::new();
    for object in objects.iter().filter(|object| object["category_id"] == 25) {
        if let Some(name) = object["type_name"].as_str() {
            *rocks.entry(name.to_owned()).or_insert(0) += 1;
        }
    }
    rocks
}

impl Survey {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        Self::with(Connection::open(path).map_err(problem)?)
    }

    fn with(database: Connection) -> Result<Self, String> {
        database
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS rock (
                    site INTEGER NOT NULL, name TEXT NOT NULL, count INTEGER NOT NULL,
                    seen INTEGER NOT NULL, PRIMARY KEY (site, name));
                 CREATE TABLE IF NOT EXISTS danger (
                    site INTEGER PRIMARY KEY, hostiles INTEGER NOT NULL, seen INTEGER NOT NULL);
                 CREATE TABLE IF NOT EXISTS yield (
                    rock TEXT NOT NULL, material TEXT NOT NULL, PRIMARY KEY (rock, material));",
            )
            .map_err(problem)?;
        Ok(Self(database))
    }

    /// Keeps kinds that this scan missed, since the ship may see only part of the site.
    pub fn rocks(&self, site: i64, rocks: &HashMap<String, i64>) -> Result<(), String> {
        for (name, count) in rocks {
            self.0
                .execute(
                    "INSERT INTO rock VALUES (?1, ?2, ?3, ?4) ON CONFLICT (site, name)
                     DO UPDATE SET count = excluded.count, seen = excluded.seen",
                    params![site, name, count, now()],
                )
                .map_err(problem)?;
        }
        Ok(())
    }

    /// Notes the hostiles at a site. Within an hour, the highest number stands.
    pub fn danger(&self, site: i64, hostiles: i64) -> Result<(), String> {
        self.0
            .execute(
                "INSERT INTO danger VALUES (?1, ?2, ?3) ON CONFLICT (site) DO UPDATE SET
                 hostiles = CASE WHEN excluded.seen - seen < 3600
                    THEN max(hostiles, excluded.hostiles) ELSE excluded.hostiles END,
                 seen = excluded.seen",
                params![site, hostiles, now()],
            )
            .map(|_| ())
            .map_err(problem)
    }

    pub fn yields(&self, rock: &str, material: &str) -> Result<(), String> {
        self.0
            .execute(
                "INSERT OR IGNORE INTO yield VALUES (?1, ?2)",
                [rock, material],
            )
            .map(|_| ())
            .map_err(problem)
    }

    /// Adds what is known to each site of the map. A site without known asteroids keeps one row.
    fn list(&self, sites: &[Value]) -> Result<Vec<Value>, String> {
        let mut materials: HashMap<String, Vec<String>> = HashMap::new();
        let mut query = self
            .0
            .prepare("SELECT rock, material FROM yield ORDER BY material")
            .map_err(problem)?;
        for row in query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(problem)?
        {
            let (rock, material): (String, String) = row.map_err(problem)?;
            materials.entry(rock).or_default().push(material);
        }
        let mut query = self
            .0
            .prepare("SELECT name, count, seen FROM rock WHERE site = ?1 ORDER BY count DESC, name")
            .map_err(problem)?;
        let mut list = Vec::new();
        for site in sites {
            let id = site["site_id"].as_str().and_then(|id| id.parse().ok());
            let id: i64 = id.ok_or("A site has no ID.")?;
            let hostiles: Option<i64> = self
                .0
                .query_row("SELECT hostiles FROM danger WHERE site = ?1", [id], |row| {
                    row.get(0)
                })
                .ok();
            let mut base = site.clone();
            base["hostiles"] = json!(hostiles);
            let known = list.len();
            let rows = query
                .query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .map_err(problem)?;
            for row in rows {
                let (name, count, seen): (String, i64, i64) = row.map_err(problem)?;
                let mut entry = base.clone();
                entry["materials"] = json!(materials.get(&name));
                entry["rock"] = json!(name);
                entry["count"] = json!(count);
                entry["seen"] = json!(seen);
                list.push(entry);
            }
            if list.len() == known {
                list.push(base);
            }
        }
        Ok(list)
    }
}

/// The system's sites, each with its belt. The map lists a belt first, then the sites in it.
fn sites(map: &Value, kelvin: impl Fn(&Value) -> Option<f64>) -> Vec<Value> {
    let bodies = map["celestials"].as_array().map_or(&[][..], Vec::as_slice);
    let named = |kind: &str| {
        bodies
            .iter()
            .filter(|body| body["kind"] == kind)
            .filter_map(|body| body["name"].as_str())
            .collect::<Vec<_>>()
    };
    let belts = named("asteroid_belt_cluster");
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    let mut sites: Vec<Value> = Vec::new();
    let mut belt = None;
    for body in bodies {
        let name = body["name"].as_str().unwrap_or("");
        match body["kind"].as_str() {
            Some("asteroid_belt_cluster") => {
                let short = name.to_lowercase().replace("asteroid belt", "belt");
                let mut letters = short.chars();
                let mut title: String = letters
                    .next()
                    .into_iter()
                    .flat_map(char::to_uppercase)
                    .chain(letters)
                    .collect();
                let number = numbers.entry(name).or_insert(0);
                *number += 1;
                if belts.iter().filter(|other| **other == name).count() > 1 {
                    title += &format!(" {number}");
                }
                belt = Some((title, kelvin(&body["item_id"])));
            }
            Some("site") => {
                if let (Some((belt, kelvin)), Some(id)) = (&belt, body["item_id"].as_u64()) {
                    sites.push(json!({"site_id": id.to_string(), "site": name, "belt": belt, "kelvin": kelvin}));
                }
            }
            // Anything else ends the belt, apart from the belt that wraps its clusters.
            _ => belt = None,
        }
    }
    // Number the sites that share a name within one belt, in the order of the map.
    let twins: Vec<_> = sites
        .iter()
        .map(|site| (site["belt"].clone(), site["site"].clone()))
        .collect();
    for (index, site) in sites.iter_mut().enumerate() {
        let twin = &twins[index];
        if twins.iter().filter(|other| *other == twin).count() > 1 {
            let number = twins[..=index]
                .iter()
                .filter(|other| *other == twin)
                .count();
            site["site"] = json!(format!("{} {number}", twin.1.as_str().unwrap_or("Site")));
        }
    }
    sites
}

/// The map of a system does not change, so each is read once.
static MAPS: Mutex<Option<(u64, Vec<Value>)>> = Mutex::new(None);

fn known_sites(send: Send, system: u64) -> Result<Vec<Value>, String> {
    let mut maps = MAPS.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((id, sites)) = maps.as_ref()
        && *id == system
    {
        return Ok(sites.clone());
    }
    let found = sites(&send("get_map_info", json!({}))?, |belt| {
        crate::training::site_temperature(send, belt)
    });
    // A belt's detail can load late. Read the map again next time in that case.
    if !found.is_empty() && found.iter().all(|site| site["kelvin"].is_number()) {
        *maps = Some((system, found.clone()));
    }
    Ok(found)
}

/// Records the asteroids around the ship if it is at a known site.
fn look(send: Send, survey: &Survey, sites: &[Value]) -> Result<(), String> {
    let scan = send(
        "list_nearby",
        json!({"category_ids": [11, 25], "distance": REACH}),
    )?;
    let objects = scan["objects"].as_array().map_or(&[][..], Vec::as_slice);
    let rocks = count(objects);
    if rocks.is_empty() {
        return Ok(());
    }
    let places = crate::continuity::cast_sites(send)?;
    let here = places
        .as_array()
        .into_iter()
        .flatten()
        .filter(|place| {
            place["distance"].as_f64().is_some_and(|far| far < AT_SITE)
                && sites.iter().any(|site| site["site_id"] == place["id"])
        })
        .min_by(|a, b| {
            let far = |place: &Value| place["distance"].as_f64().unwrap_or(f64::INFINITY);
            far(a).total_cmp(&far(b))
        })
        .and_then(|place| place["id"].as_str()?.parse().ok());
    if let Some(site) = here {
        survey.rocks(site, &rocks)?;
        let hostiles = objects.iter().filter(|object| is_hostile(object)).count();
        survey.danger(site, hostiles as i64)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn continuity_survey(window: WebviewWindow) -> Result<Value, String> {
    let path = home::file(&window)?.with_file_name("survey.db");
    crate::continuity::run(window, move || {
        let ship = call("get_ship_state", json!({}))?;
        let system = ship["solar_system_id"]
            .as_u64()
            .ok_or("The current system is unavailable.")?;
        let sites = known_sites(&call, system)?;
        let survey = Survey::open(&path)?;
        if ship["in_space"] == true {
            // The list is still useful when this reading fails.
            let _ = look(&call, &survey, &sites);
        }
        Ok(json!(survey.list(&sites)?))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> Vec<Value> {
        let body =
            |id: u64, kind: &str, name: &str| json!({"item_id": id, "kind": kind, "name": name});
        let map = json!({"celestials": [
            body(1, "planet", "Planet"),
            body(2, "asteroid_belt", ""),
            body(3, "asteroid_belt_cluster", "OUTER ASTEROID BELT"),
            body(4, "site", "Quarry"), body(5, "site", "Pebble"), body(6, "site", "Quarry"),
            body(7, "asteroid_belt", ""),
            body(8, "asteroid_belt_cluster", "OUTER ASTEROID BELT"),
            body(9, "site", "Quarry"),
            body(10, "asteroid_belt_cluster", "INNER ASTEROID BELT"),
            body(11, "site", "Hot Cluster"),
            body(12, "stellar_object", "Sun"), body(13, "site", "Elsewhere"),
        ]});
        sites(&map, |belt| {
            Some(if *belt == json!(10) { 800. } else { 120. })
        })
    }

    #[test]
    fn sites_carry_their_belt_and_a_number_when_names_repeat() {
        let names: Vec<_> = map()
            .iter()
            .map(|site| {
                format!(
                    "{} · {}",
                    site["site"].as_str().unwrap(),
                    site["belt"].as_str().unwrap()
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                "Quarry 1 · Outer belt 1",
                "Pebble · Outer belt 1",
                "Quarry 2 · Outer belt 1",
                "Quarry · Outer belt 2",
                "Hot Cluster · Inner belt"
            ]
        );
        assert_eq!(map()[4]["kelvin"], 800.);
    }

    #[test]
    fn the_list_joins_rocks_materials_and_danger() {
        let survey = Survey::with(Connection::open_in_memory().unwrap()).unwrap();
        let rocks = |pairs: &[(&str, i64)]| {
            pairs
                .iter()
                .map(|(name, count)| ((*name).to_owned(), *count))
                .collect::<HashMap<_, _>>()
        };
        survey
            .rocks(4, &rocks(&[("Flint", 5), ("Char", 2)]))
            .unwrap();
        // A later partial scan updates Flint and keeps Char.
        survey.rocks(4, &rocks(&[("Flint", 3)])).unwrap();
        survey.danger(4, 6).unwrap();
        survey.danger(4, 1).unwrap();
        survey.yields("Flint", "Nickel-iron").unwrap();
        survey.yields("Flint", "Nickel-iron").unwrap();
        let list = survey.list(&map()).unwrap();
        assert_eq!(list.len(), 6);
        assert_eq!(list[0]["rock"], "Flint");
        assert_eq!(list[0]["count"], 3);
        assert_eq!(list[0]["materials"], json!(["Nickel-iron"]));
        assert_eq!(list[0]["hostiles"], 6);
        assert_eq!(list[1]["rock"], "Char");
        assert!(list[1]["materials"].is_null());
        assert!(list[2]["rock"].is_null() && list[2]["hostiles"].is_null());
    }

    #[test]
    fn only_a_nearby_site_is_recorded() {
        for (distance, known) in [(20_000., true), (2e9, false)] {
            let survey = Survey::with(Connection::open_in_memory().unwrap()).unwrap();
            let send = |name: &str, _: Value| {
                Ok(match name {
                    "list_nearby" => json!({"objects": [
                        {"category_id": 25, "type_name": "Flint"}, {"category_id": 25, "type_name": "Flint"},
                        {"category_id": 11, "type_name": "Grave Shambler"},
                    ]}),
                    _ => {
                        json!({"targets": [{"kind": "site", "target_id": 5, "name": "Pebble", "distance": distance}]})
                    }
                })
            };
            look(&send, &survey, &map()).unwrap();
            let pebble = &survey.list(&map()).unwrap()[1];
            assert_eq!(
                pebble["count"] == 2 && pebble["hostiles"] == 1,
                known,
                "{pebble}"
            );
        }
    }

    /// Reads the map and the survey, and changes nothing in the game:
    /// `SURVEY=<file> cargo test lists_the_live_survey -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the running game"]
    fn lists_the_live_survey() {
        let file = std::env::var("SURVEY").expect("Set SURVEY.");
        let system = call("get_ship_state", json!({})).unwrap()["solar_system_id"]
            .as_u64()
            .unwrap();
        let sites = known_sites(&call, system).unwrap();
        let fitted = call("list_modules", json!({})).unwrap();
        for module in crate::continuity::switches(&fitted) {
            println!("module {module}");
        }
        for row in Survey::open(Path::new(&file))
            .unwrap()
            .list(&sites)
            .unwrap()
        {
            println!("{row}");
        }
    }
}
