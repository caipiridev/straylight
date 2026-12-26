use crate::flight_path::{CastTarget, FlightPath, module_pulse};
use crate::ghost_protocol::call;
use crate::home;
use crate::pilot;
use crate::route_safety::{self, check_heading};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};
use tauri::{Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const LABEL: &str = "continuity";
const NEARBY_RANGE: u64 = 500_000;
const LEAP_PULSE: Duration = Duration::from_secs(2);

#[tauri::command]
pub async fn open_continuity(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(LABEL) {
        window.show().map_err(|error| error.to_string())?;
        return window.set_focus().map_err(|error| error.to_string());
    }
    let window = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Continuity · Flight control")
        .inner_size(550., 850.)
        .min_inner_size(340., 470.)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .build()
        .map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let overlay = window.clone();
        window
            .run_on_main_thread(move || set_fullscreen_overlay(&overlay))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn set_fullscreen_overlay(window: &WebviewWindow) {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior as Behavior};

    if let Ok(handle) = window.ns_window() {
        // Tauri owns this NSWindow, and the callback runs on AppKit's main thread.
        if let Some(native) = unsafe { handle.cast::<NSWindow>().as_ref() } {
            let mut behavior = native.collectionBehavior();
            behavior.remove(Behavior::FullScreenPrimary);
            behavior.insert(Behavior::FullScreenAuxiliary);
            native.setCollectionBehavior(behavior);
        }
    }
}

pub async fn run(
    window: WebviewWindow,
    command: impl FnOnce() -> Result<Value, String> + Send + 'static,
) -> Result<Value, String> {
    if window.label() != LABEL {
        return Err("Open the Continuity window to use flight controls.".to_owned());
    }
    tauri::async_runtime::spawn_blocking(command)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn continuity_status(
    window: WebviewWindow,
    flight_path: tauri::State<'_, Arc<FlightPath>>,
) -> Result<Value, String> {
    let flight_path = Arc::clone(&flight_path);
    let home = home::file(&window).and_then(|path| home::load(&path));
    run(window, move || {
        let ship = call("get_ship_state", json!({}))?;
        let dock = call("get_dock_status", json!({}))?;
        let flight = if ship["in_space"] == true && dock["docked"] != true {
            call("get_flight_input", json!({}))?
        } else {
            Value::Null
        };
        let leap = call("list_abilities", json!({}))
            .map(|abilities| {
                leap_module(&abilities).map(|module| {
                    let activation = leap_activation(module);
                    json!({
                        "active": module["active"],
                        "ready": activation["usable"],
                        "reason": activation["reason"],
                        "pulse_seconds": LEAP_PULSE.as_secs(),
                    })
                })
            })
            .unwrap_or_default();
        let threats = if ship["in_space"] == true {
            call("list_targets", json!({}))
                .ok()
                .map(|targets| threats(&targets))
        } else {
            None
        };
        let fitted = call("list_modules", json!({})).unwrap_or_default();
        let sensors = (ship["in_space"] == true)
            .then(|| sensors(&fitted))
            .flatten();
        Ok(json!({
            "threats": threats, "sensors": sensors, "modules": switches(&fitted),
            "character": pilot::character(), "ship": ship, "dock": dock,
            "guided": flight["guided"], "leap": leap, "flight_phase": flight_path.phase(),
            "route": flight_path.route(), "forward": flight["forward"],
            "home": home::status(&home, &ship),
        }))
    })
    .await
}

/// Whether any sensor that finds nearby objects is online, or None if the ship has none or the game
/// gives no answer. The analyzer and the scanner only look where they are aimed.
fn sensors(fitted: &Value) -> Option<bool> {
    let mut online = fitted["modules"]
        .as_array()?
        .iter()
        .filter(|module| {
            module["group_name"] == "Sensor"
                && module["type_name"] != "Material Analyzer"
                && module["type_name"] != "Directional Scanner"
        })
        .map(|module| module["online"] == true)
        .peekable();
    online.peek()?;
    Some(online.any(|online| online))
}

/// The modules that the pilot can switch, each with the button it belongs to. Racks feed the weapons,
/// so they count as turrets. The Material Analyzer serves surveying and is left out.
pub fn switches(fitted: &Value) -> Vec<Value> {
    let modules = fitted["modules"].as_array().map_or(&[][..], Vec::as_slice);
    let switchable = modules
        .iter()
        .filter(|module| module["power_switch"] == true);
    switchable
        .filter_map(|module| {
            let name = module["type_name"].as_str()?;
            let group = match module["group_name"].as_str()? {
                "Sensor" if name != "Material Analyzer" => "Sensors",
                "Extractor" | "Weapon" => "Turrets",
                "Storage" if name.ends_with("Rack") => "Turrets",
                "Propulsion" | "Cast Controller" | "Cast Torch" | "Torch Ejector" => "Flight",
                "Manufacturing" => "Industry",
                "Countermeasure" if name == "Displacement Shield" => "Shield",
                _ => return None,
            };
            let id = &module["module_id"];
            let id = id
                .as_u64()
                .map(|id| id.to_string())
                .or_else(|| id.as_str().map(str::to_owned))?;
            Some(json!({
                "id": id, "name": name, "group": group, "outside": module["side"] == "exterior",
                "online": module["online"] == true, "active": module["active"] == true,
                "reason": module["offline_reason"],
            }))
        })
        .collect()
}

fn members(send: route_safety::Send, group: &str) -> Result<Vec<Value>, String> {
    let mut found = switches(&send("list_modules", json!({}))?);
    found.retain(|module| module["group"] == group);
    if found.is_empty() {
        return Err("No such module is fitted.".to_owned());
    }
    Ok(found)
}

/// Switches every module of a group and reports those that did not follow.
fn switch_group(send: route_safety::Send, group: &str, online: bool) -> Result<Value, String> {
    let mut modules = members(send, group)?;
    // Interior modules feed the ones outside, so they come on first and go off last.
    modules.sort_by_key(|module| (module["outside"] == true) == online);
    let mut refusal = None;
    for module in modules.iter().filter(|module| module["online"] != online) {
        let order = json!({"module_id": module["id"], "online": online});
        if let Err(reason) = send("set_module_online", order) {
            refusal = Some(reason);
        }
    }
    let left: Vec<_> = members(send, group)?
        .into_iter()
        .filter(|module| module["online"] != online)
        .collect();
    let held = left.iter().find_map(|module| module["reason"].as_str());
    Ok(json!({
        "left": left.iter().map(|module| &module["name"]).collect::<Vec<_>>(),
        "reason": held.map(str::to_owned).or(refusal),
    }))
}

/// Raises or lowers the shield. The game does not power it down while it is active, so lowering
/// leaves it online and ready.
fn switch_shield(send: route_safety::Send, up: bool, pause: Duration) -> Result<Value, String> {
    let shields = members(send, "Shield")?;
    let mut refusal = None;
    for shield in shields.iter().filter(|shield| shield["active"] != up) {
        let id = &shield["id"];
        if up && shield["online"] != true {
            send(
                "set_module_online",
                json!({"module_id": id, "online": true}),
            )?;
        }
        let command = if up {
            "activate_module"
        } else {
            "deactivate_module"
        };
        // The module's slot can lag a moment behind its power switch.
        for attempt in 0..5 {
            if attempt > 0 {
                thread::sleep(pause);
            }
            refusal = send(command, json!({"module_id": id})).err();
            if refusal.is_none() {
                break;
            }
        }
    }
    for _ in 0..5 {
        if members(send, "Shield")?
            .iter()
            .all(|shield| shield["active"] == up)
        {
            return Ok(json!({"left": [], "reason": null}));
        }
        thread::sleep(pause);
    }
    Ok(json!({"left": ["Displacement Shield"], "reason": refusal}))
}

#[tauri::command]
pub async fn continuity_switch_modules(
    window: WebviewWindow,
    flight_path: tauri::State<'_, Arc<FlightPath>>,
    mining: tauri::State<'_, Arc<crate::mining::Mining>>,
    group: String,
    online: bool,
) -> Result<Value, String> {
    if !online && (flight_path.phase().is_some() || mining.running()) {
        return Err("Stop the flight or mining before switching modules off.".to_owned());
    }
    run(window, move || {
        if group == "Shield" {
            switch_shield(&call, online, Duration::from_millis(700))
        } else {
            switch_group(&call, &group, online)
        }
    })
    .await
}

/// Who holds a lock on the ship and who attacks it, by ball ID. IDs are text because they are too
/// large for a JavaScript number.
fn threats(targets: &Value) -> Value {
    let ids = |key: &str| -> Vec<String> {
        targets[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let id = entry.get("ball_id").unwrap_or(entry);
                id.as_str()
                    .map(str::to_owned)
                    .or_else(|| id.as_u64().map(|id| id.to_string()))
            })
            .collect()
    };
    json!({"locked_by": ids("targeted_by"), "attacked_by": ids("attacking_me")})
}

#[tauri::command]
pub async fn continuity_calibration_sample(window: WebviewWindow) -> Result<Value, String> {
    static CLOCK: OnceLock<Instant> = OnceLock::new();
    run(window, || {
        let ship = call("get_ship_state", json!({}))?;
        let sample_ms = CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64;
        if ship["in_space"] != true
            || ship["berthed"] == true
            || call("get_dock_status", json!({}))?["docked"] == true
        {
            return Err("Calibration recording requires an undocked ship in space.".to_owned());
        }
        let flight = call("get_flight_input", json!({}))?;
        let abilities = call("list_abilities", json!({})).ok();
        let leap = abilities
            .as_ref()
            .and_then(leap_module)
            .map(|module| &module["active"]);
        Ok(json!({
            "sample_ms": sample_ms,
            "ship": ship["ship_name"], "ship_type": ship["type_id"],
            "position": ship["position"], "velocity": ship["velocity"],
            "speed": ship["speed"], "max_speed": ship["max_speed"],
            "throttle": ship["speed_fraction"], "forward": flight["forward"],
            "leap_active": leap,
        }))
    })
    .await
}

fn nearby() -> Result<Value, String> {
    let mut data = call("list_nearby", json!({"distance": NEARBY_RANGE}))?;
    if let Some(objects) = data["objects"].as_array_mut() {
        for object in objects {
            for key in ["ball_id", "item_id"] {
                if let Some(id) = object[key].as_u64() {
                    object[key] = json!(id.to_string());
                }
            }
        }
    }
    Ok(data)
}

#[tauri::command]
pub async fn continuity_destinations(
    window: WebviewWindow,
    priority: Option<Vec<String>>,
) -> Result<Value, String> {
    run(window, move || {
        let mut data = nearby()?;
        let Some(objects) = data["objects"].as_array_mut() else {
            return Err("Ghost Protocol returned no nearby object list.".to_owned());
        };
        let ball_id = |object: &Value| {
            let id = &object["ball_id"];
            id.as_u64().or_else(|| id.as_str()?.parse().ok())
        };
        if let Ok(owned) = call(
            "list_nearby",
            json!({"mine": true, "distance": NEARBY_RANGE}),
        ) && let Some(owned) = owned["objects"].as_array()
        {
            let owned_ids: HashSet<_> = owned.iter().filter_map(ball_id).collect();
            for object in objects.iter_mut() {
                object["owned"] = json!(ball_id(object).is_some_and(|id| owned_ids.contains(&id)));
            }
        }
        let nearby_ids = objects
            .iter()
            .filter_map(|object| object["ball_id"].as_str())
            .collect::<Vec<_>>();
        let mut ids = Vec::new();
        let priorities = priority.unwrap_or_default();
        for id in priorities
            .iter()
            .map(String::as_str)
            .filter(|id| nearby_ids.contains(id))
            .chain(nearby_ids.iter().copied())
        {
            if ids.len() >= 24 {
                break;
            }
            if !ids.iter().any(|existing| existing == id) {
                ids.push(id.to_owned());
            }
        }
        let bearings = thread::scope(|scope| {
            let workers: Vec<_> = ids
                .chunks(4)
                .map(|ids| {
                    scope.spawn(move || {
                        ids.iter()
                            .filter_map(|id| {
                                call("get_direction", json!({"ball_id": id}))
                                    .ok()
                                    .map(|bearing| (id.as_str(), bearing))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            workers
                .into_iter()
                .filter_map(|worker| worker.join().ok())
                .flatten()
                .collect::<std::collections::HashMap<_, _>>()
        });
        for object in objects.iter_mut() {
            if let Some(bearing) = object["ball_id"].as_str().and_then(|id| bearings.get(id)) {
                object["bearing"] = bearing.clone();
                if bearing["distance"].is_number() {
                    object["distance"] = bearing["distance"].clone();
                }
            }
        }
        Ok(data)
    })
    .await
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Control {
    Fly { ball_id: String, distance: f64 },
    PrepareCast { target_id: String, launch: bool },
    CastHome,
    Dock,
    Undock,
    Flee,
    Throttle { fraction: f64 },
    Leap,
    ReleaseLeap,
    Stop,
}

pub fn cast_sites(send: route_safety::Send) -> Result<Value, String> {
    let mut targets = Vec::new();
    // The game lists at most 60 targets a page. The page limit guards against a list that never ends.
    for _ in 0..50 {
        let response = send("list_cast_targets", json!({"offset": targets.len()}))?;
        let page = response["targets"]
            .as_array()
            .or_else(|| response.as_array())
            .ok_or("Ghost Protocol returned no cast target list.")?;
        targets.extend(page.iter().cloned());
        if response["truncated"] != true || page.is_empty() {
            break;
        }
    }
    // Targets are ordered by range, so one can move between pages while the ship drifts.
    let mut seen = HashSet::new();
    let sites: Vec<_> = targets
        .iter()
        .filter(|target| target["kind"] == "site")
        .filter_map(|target| {
            let id = target.get("target_id").or_else(|| target.get("id"))?;
            let id = id
                .as_str()
                .map(str::to_owned)
                .or_else(|| id.as_u64().map(|id| id.to_string()))?;
            seen.insert(id.clone())
                .then(|| json!({"id": id, "name": target["name"], "distance": target["distance"]}))
        })
        .collect();
    Ok(json!(sites))
}

pub fn cast_site(send: route_safety::Send, id: String) -> Result<CastTarget, String> {
    let sites = cast_sites(send)?;
    let site = sites
        .as_array()
        .and_then(|sites| sites.iter().find(|site| site["id"] == id))
        .ok_or("Choose a current in-system cast destination.")?;
    Ok(CastTarget::Site(id, site["distance"].as_f64()))
}

#[tauri::command]
pub async fn continuity_cast_targets(window: WebviewWindow) -> Result<Value, String> {
    run(window, || cast_sites(&call)).await
}

#[tauri::command]
pub async fn continuity_set_home(window: WebviewWindow) -> Result<Value, String> {
    let path = home::file(&window)?;
    run(window, move || home::set(&call, &path)).await
}

fn leap_module(abilities: &Value) -> Option<&Value> {
    let modules = abilities["modules"].as_array()?;
    let leaps = || {
        modules
            .iter()
            .filter(|module| module["slot_mode"] == "leap")
    };
    leaps()
        .find(|module| module["active"] == true)
        .or_else(|| leaps().find(|module| leap_activation(module)["usable"] == true))
        .or_else(|| leaps().next())
}

fn leap_activation(module: &Value) -> &Value {
    module["abilities"]
        .as_array()
        .and_then(|abilities| {
            abilities.iter().find(|ability| {
                ability["commands"]
                    .as_array()
                    .is_some_and(|commands| commands.iter().any(|name| name == "activate_module"))
            })
        })
        .unwrap_or(&Value::Null)
}

pub fn ready_leap_id(abilities: &Value) -> Option<Value> {
    let module = leap_module(abilities)?;
    (module["active"] != true && leap_activation(module)["usable"] == true)
        .then(|| module["module_id"].clone())
        .filter(|id| id.is_number() || id.is_string())
}

fn leap_pulse(
    mut send: impl FnMut(&str, Value) -> Result<Value, String>,
    hold: impl FnOnce(),
) -> Result<Value, String> {
    let flight = send("get_flight_input", json!({}))?;
    if flight["guided"]["flight"].is_string() {
        return Err("Stop guided flight before using Leap.".to_owned());
    }

    let abilities = send("list_abilities", json!({}))?;
    let leap = leap_module(&abilities).ok_or("No Leap module is fitted.")?;
    let activation = leap_activation(leap);
    if leap["active"] == true || activation["usable"] != true {
        let reason = activation["reason"].as_str().unwrap_or("unavailable");
        return Err(format!("Leap is not ready ({reason})."));
    }

    module_pulse(send, &leap["module_id"], hold)
}

#[tauri::command]
pub async fn continuity_control(
    window: WebviewWindow,
    action: Control,
    flight_path: tauri::State<'_, Arc<FlightPath>>,
    mining: tauri::State<'_, Arc<crate::mining::Mining>>,
) -> Result<Value, String> {
    if window.label() != LABEL {
        return Err("Open the Continuity window to use flight controls.".to_owned());
    }
    if matches!(action, Control::Stop | Control::Flee) {
        mining.cancel();
    } else if mining.running() {
        return Err("Stop automatic mining before flying.".to_owned());
    }
    let flight_path = Arc::clone(&flight_path);
    let home_file = home::file(&window);
    run(window, move || match action {
        Control::Fly { ball_id, distance } => {
            if !matches!(ball_id.parse::<u64>(), Ok(id) if id != 0)
                || !ball_id.bytes().all(|byte| byte.is_ascii_digit())
                || !distance.is_finite()
                || distance < 1.
            {
                return Err(
                    "Select a destination and enter a positive stopping distance.".to_owned(),
                );
            }
            let objects = nearby()?;
            let object = objects["objects"]
                .as_array()
                .and_then(|objects| objects.iter().find(|object| object["ball_id"] == ball_id))
                .ok_or("The destination is no longer nearby. Refresh the list.")?;
            let nearby_distance = object["distance"].as_f64().unwrap_or(f64::INFINITY);
            if nearby_distance < distance {
                let bearing = call("get_direction", json!({"ball_id": ball_id}))?;
                let current_distance = bearing["distance"]
                    .as_f64()
                    .ok_or("The target distance is unavailable.")?;
                if current_distance < distance - 25. {
                    let ship = call("get_ship_state", json!({}))?;
                    return flight_path.fly_offset(
                        &call,
                        &ball_id,
                        distance,
                        &ship["position"],
                        &bearing,
                    );
                }
            }
            let home_file = home_file?;
            let home = home::load(&home_file)?.and_then(|home| {
                home.position_in(&call("get_ship_state", json!({})).ok()?)
                    .ok()
            });
            let folder = home_file.with_file_name("training");
            let log = crate::training::flight_log(&folder);
            log("start", json!({"fly_to": object, "gap": distance}));
            flight_path.fly(&call, &ball_id, distance, object, home, &log)
        }
        Control::PrepareCast { target_id, launch } => {
            flight_path.prepare_cast(&call, &cast_site(&call, target_id)?, launch)
        }
        Control::CastHome => {
            let file = home_file?;
            let home = home::load(&file)?.ok_or("Set Home before returning to it.")?;
            let ship = call("get_ship_state", json!({}))?;
            let point = home.destination(&ship)?;
            let near = route_safety::vector(&ship["position"]).is_some_and(|here| {
                route_safety::norm(route_safety::sub(point, here)) < crate::training::LEAP_HOME
            });
            if near && pilot::calibrated(&ship) {
                let log = crate::training::flight_log(&file.with_file_name("training"));
                return flight_path.fly_home(&call, point, &log);
            }
            flight_path.prepare_cast(&call, &CastTarget::Point(point), true)
        }
        Control::Dock => {
            let file = home_file?;
            let ship = call("get_ship_state", json!({}))?;
            if !pilot::calibrated(&ship) {
                return Err(
                    "Docking is set up for another ship. See Pilot settings in the README."
                        .to_owned(),
                );
            }
            let home = home::load(&file)?.and_then(|home| home.position_in(&ship).ok());
            crate::dock::Docking {
                path: &flight_path,
                send: &call,
                log: &crate::training::flight_log(&file.with_file_name("training")),
                pace: Duration::from_millis(250),
            }
            .run(home)
        }
        Control::Undock => crate::dock::Docking {
            path: &flight_path,
            send: &call,
            log: &crate::training::flight_log(&home_file?.with_file_name("training")),
            pace: Duration::from_millis(250),
        }
        .undock(),
        Control::Flee => {
            let ship = call("get_ship_state", json!({}))?;
            if ship["in_space"] != true || call("get_dock_status", json!({}))?["docked"] == true {
                return Err("Undock before fleeing.".to_owned());
            }
            // An unreadable Home must not keep the ship in danger.
            let file = home_file?;
            let home = home::load(&file)
                .ok()
                .flatten()
                .and_then(|home| home.position_in(&ship).ok());
            let log = crate::training::flight_log(&file.with_file_name("training"));
            flight_path.flee(&call, home, &log)
        }
        Control::Throttle { fraction } if (-0.25..=1.).contains(&fraction) => {
            flight_path.manual(|| {
                if fraction != 0. {
                    check_heading(&call, 20_000., fraction < 0.)?;
                }
                call("set_throttle", json!({"fraction": fraction}))
            })
        }
        Control::Throttle { .. } => Err("Throttle must be between −25% and 100%.".to_owned()),
        Control::Leap => flight_path.manual(|| {
            check_heading(&call, 50_000., false)?;
            leap_pulse(call, || thread::sleep(LEAP_PULSE))
        }),
        Control::ReleaseLeap => flight_path.manual(|| {
            let abilities = call("list_abilities", json!({}))?;
            let leap = leap_module(&abilities).ok_or("No Leap module is fitted.")?;
            call("deactivate_module", json!({"module_id": leap["module_id"]}))
        }),
        Control::Stop => flight_path.stop(&call),
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn ready_leap() -> Value {
        json!({"modules": [
            {"slot_mode": "skill_shot", "module_id": 1},
            {"slot_mode": "leap", "module_id": "1000000000098", "active": false,
             "abilities": [{"commands": ["activate_module"], "usable": true}]}
        ]})
    }

    #[test]
    fn threats_keep_long_ids_exact() {
        let read = threats(&json!({
            "targeted_by": ["9200000000000000001", {"ball_id": 9_200_000_000_000_000_003_u64}],
        }));
        assert_eq!(
            read["locked_by"],
            json!(["9200000000000000001", "9200000000000000003"])
        );
        assert_eq!(read["attacked_by"], json!([]));
    }

    #[test]
    fn only_sensors_that_watch_all_around_count() {
        let fitted = |modules: Value| sensors(&json!({"modules": modules}));
        let sensor = |name: &str, online: bool| json!({"group_name": "Sensor", "type_name": name, "online": online});
        assert_eq!(fitted(json!([sensor("Directional Scanner", true)])), None);
        assert_eq!(
            fitted(json!([
                sensor("Material Analyzer", true),
                sensor("Gravity Sensor", false)
            ])),
            Some(false)
        );
        assert_eq!(
            fitted(json!([
                sensor("Gravity Sensor", false),
                sensor("Ion Tube", true)
            ])),
            Some(true)
        );
        assert_eq!(sensors(&Value::Null), None);
    }

    /// A ship whose modules answer the switch commands. Module 9 never comes online.
    struct Bench(RefCell<Vec<Value>>, RefCell<Vec<String>>);

    impl Bench {
        fn new() -> Self {
            let module = |id: u64, group: &str, name: &str, side: &str, power_switch: bool| {
                json!({"module_id": id, "group_name": group, "type_name": name, "side": side,
                    "power_switch": power_switch, "online": false, "active": false, "offline_reason": null})
            };
            let fitted = vec![
                module(1, "Sensor", "Gravity Sensor", "interior", true),
                module(2, "Sensor", "Material Analyzer", "exterior", true),
                module(3, "Extractor", "Cutting Laser", "exterior", true),
                module(4, "Weapon", "Handling Room", "interior", true),
                module(5, "Storage", "Slug Rack", "interior", true),
                module(6, "Storage", "Cargo Hold", "interior", false),
                module(7, "Manufacturing", "Emergency Printer", "interior", true),
                module(8, "Propulsion", "Leap", "interior", true),
                module(9, "Propulsion", "Thruster", "exterior", true),
                module(
                    10,
                    "Countermeasure",
                    "Displacement Shield",
                    "interior",
                    true,
                ),
                module(11, "Countermeasure", "EM Scrambler", "interior", true),
                module(12, "Power Generator", "C-Reactor", "interior", true),
            ];
            Self(RefCell::new(fitted), RefCell::default())
        }

        fn answer(&self, name: &str, args: &Value) -> Result<Value, String> {
            let mut fitted = self.0.borrow_mut();
            if name == "list_modules" {
                return Ok(json!({"modules": *fitted}));
            }
            let id = args["module_id"].as_str().unwrap();
            self.1.borrow_mut().push(format!("{name} {id}"));
            let module = &mut fitted[id.parse::<usize>().unwrap() - 1];
            match name {
                "set_module_online" if id == "9" => module["offline_reason"] = json!("misaligned"),
                "set_module_online" if module["active"] == true => return Err("active".to_owned()),
                "set_module_online" => module["online"] = args["online"].clone(),
                "activate_module" if module["online"] == true => module["active"] = json!(true),
                "deactivate_module" => module["active"] = json!(false),
                _ => return Err("offline".to_owned()),
            }
            Ok(json!({}))
        }
    }

    #[test]
    fn every_switch_belongs_to_the_right_button() {
        let bench = Bench::new();
        let of = |group: &str| {
            let send = |name: &str, args: Value| bench.answer(name, &args);
            members(&send, group)
                .unwrap()
                .iter()
                .map(|module| module["id"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(of("Sensors"), "1");
        assert_eq!(of("Turrets"), "3 4 5");
        assert_eq!(of("Flight"), "8 9");
        assert_eq!(of("Industry"), "7");
        assert_eq!(of("Shield"), "10");
        assert!(switches(&Value::Null).is_empty());
    }

    #[test]
    fn a_group_switches_together_and_names_what_did_not_follow() {
        let bench = Bench::new();
        let send = |name: &str, args: Value| bench.answer(name, &args);
        let done = json!({"left": [], "reason": null});
        assert_eq!(switch_group(&send, "Turrets", true).unwrap(), done);
        assert_eq!(switch_group(&send, "Turrets", false).unwrap(), done);
        let order: Vec<_> = bench
            .1
            .take()
            .iter()
            .map(|order| order.split(' ').nth(1).unwrap().to_owned())
            .collect();
        assert_eq!(order, ["4", "5", "3", "3", "4", "5"]);
        assert_eq!(
            switch_group(&send, "Flight", true).unwrap(),
            json!({"left": ["Thruster"], "reason": "misaligned"})
        );
        assert!(switch_group(&send, "Reactor", false).is_err());
    }

    #[test]
    fn the_shield_is_raised_after_its_power_and_lowered_without_it() {
        let bench = Bench::new();
        let send = |name: &str, args: Value| bench.answer(name, &args);
        for up in [true, false] {
            let result = switch_shield(&send, up, Duration::ZERO).unwrap();
            assert_eq!(result["left"], json!([]));
        }
        assert_eq!(
            bench.1.take(),
            [
                "set_module_online 10",
                "activate_module 10",
                "deactivate_module 10"
            ]
        );
    }

    #[test]
    fn cast_sites_reads_every_page_once() {
        let sites = cast_sites(&|name, args| {
            assert_eq!(name, "list_cast_targets");
            let site =
                |id: u64| json!({"kind": "site", "target_id": id, "name": "S", "distance": id});
            Ok(match args["offset"].as_u64().unwrap() {
                0 => json!({"truncated": true, "targets": [
                    {"kind": "system", "target_id": 1}, site(2), site(3)]}),
                3 => json!({"truncated": false, "targets": [site(3), site(4)]}),
                offset => panic!("Unexpected offset {offset}"),
            })
        })
        .unwrap();
        let ids: Vec<_> = sites
            .as_array()
            .unwrap()
            .iter()
            .map(|site| site["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["2", "3", "4"]);
    }

    #[test]
    fn pulse_holds_and_releases_only_the_leap_module() {
        let operations = RefCell::new(Vec::new());
        let result = leap_pulse(
            |command, args| {
                operations.borrow_mut().push(command.to_owned());
                match command {
                    "get_flight_input" => Ok(json!({"guided": {"flight": null}})),
                    "list_abilities" => Ok(ready_leap()),
                    "activate_module" | "deactivate_module" => {
                        assert_eq!(args, json!({"module_id": "1000000000098"}));
                        Ok(json!({"held": command == "activate_module"}))
                    }
                    _ => panic!("Unexpected command"),
                }
            },
            || operations.borrow_mut().push("hold".to_owned()),
        );
        assert!(result.is_ok());
        assert_eq!(
            operations.into_inner(),
            [
                "get_flight_input",
                "list_abilities",
                "activate_module",
                "hold",
                "deactivate_module"
            ]
        );
    }

    #[test]
    fn lost_activation_reply_still_attempts_release() {
        let mut released = false;
        let result = leap_pulse(
            |command, _| match command {
                "get_flight_input" => Ok(json!({"guided": {"flight": null}})),
                "list_abilities" => Ok(ready_leap()),
                "activate_module" => Err("Connection lost.".to_owned()),
                "deactivate_module" => {
                    released = true;
                    Ok(json!({"held": false}))
                }
                _ => panic!("Unexpected command"),
            },
            || panic!("Holding requires confirmation"),
        );
        assert_eq!(result, Err("Connection lost.".to_owned()));
        assert!(released);
    }

    #[test]
    fn pulse_preserves_an_active_guided_flight() {
        let result = leap_pulse(
            |command, _| {
                assert_eq!(command, "get_flight_input");
                Ok(json!({"guided": {"flight": "fly_to"}}))
            },
            || panic!("Leap must not interrupt guided flight"),
        );
        assert_eq!(
            result,
            Err("Stop guided flight before using Leap.".to_owned())
        );
    }
}
