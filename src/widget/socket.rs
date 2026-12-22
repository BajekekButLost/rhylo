use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Map, Value};

use super::options::{Input, Options, Part, Show};
use super::view::Geometry;
use crate::overrides::{self, Override};
use crate::setting_keys::normalize;

const CONTROLS_HINT: &str = "playback control has its own option, set interactive to all, parts or off";

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum Request {
    Geometry(Map<String, Value>),
    Set(Map<String, Value>),
    Show,
    Hide,
    State,
    NowPlaying,
    ReloadConfig,
    LibraryChanged(crate::ipc::LibraryChange),
}

pub type Incoming = crate::ipc::Incoming<Request>;

pub fn path(name: &str) -> PathBuf {
    let file = format!("widget-{name}.sock");
    match (crate::config::base_dir(), dirs::runtime_dir()) {
        (None, Some(run)) => run.join("rhylo").join(file),
        _ => crate::config::state_dir().join(file),
    }
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|n| n as f32).filter(|n| n.is_finite())
}

pub fn rect(v: &Value, what: &str) -> Result<Option<[f32; 4]>, String> {
    let bad = || format!("{what} needs [x, y, width, height] or {{\"x\", \"y\", \"width\", \"height\"}} in pixels, or null");
    let r = match v {
        Value::Null => return Ok(None),
        Value::Array(a) if a.len() == 4 => {
            let n: Vec<f32> = a.iter().filter_map(number).collect();
            if n.len() != 4 {
                return Err(bad());
            }
            [n[0], n[1], n[2], n[3]]
        }
        Value::Object(o) => {
            let get = |keys: &[&str]| keys.iter().find_map(|k| o.get(*k)).and_then(number);
            match (get(&["x"]), get(&["y"]), get(&["width", "w"]), get(&["height", "h"])) {
                (Some(x), Some(y), Some(w), Some(h)) => [x, y, w, h],
                _ => return Err(bad()),
            }
        }
        _ => return Err(bad()),
    };
    if r[2] < 0.0 || r[3] < 0.0 {
        return Err(format!("{what} needs a width and height that are not negative"));
    }
    Ok(Some(r))
}

pub fn geometry(map: &Map<String, Value>, current: &Geometry) -> Result<Geometry, String> {
    let mut g = current.clone();
    for (key, value) in map {
        match key.as_str() {
            "content" => g.content = rect(value, "content")?,
            "clip" => g.clip = rect(value, "clip")?,
            "radius" => {
                g.radius = match value {
                    Value::Null => None,
                    v => Some(number(v).filter(|r| *r >= 0.0).ok_or("radius needs a number of pixels, 0 or more, or null")?),
                }
            }
            "opacity" => g.opacity = number(value).filter(|o| (0.0..=1.0).contains(o)).ok_or("opacity needs a number from 0 to 1")?,
            "visible" => g.visible = value.as_bool().ok_or("visible needs true or false")?,
            other => return Err(format!("geometry has no “{other}”, it takes content, clip, radius, opacity and visible")),
        }
    }
    Ok(g)
}

pub fn text(v: &Value) -> Result<String, String> {
    match v {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(if *b { "on" } else { "off" }.into()),
        _ => Err("values need to be text, numbers or true/false".into()),
    }
}

pub fn pairs(map: &Map<String, Value>) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (key, value) in map {
        match key.as_str() {
            "values" => {
                let all = value.as_object().ok_or("values needs an object of option names and values")?;
                for (k, v) in all {
                    out.push((k.clone(), text(v)?));
                }
            }
            "key" | "value" => {}
            other => return Err(format!("set has no “{other}”, it takes key and value, or values")),
        }
    }
    match (map.get("key"), map.get("value")) {
        (Some(Value::String(k)), Some(v)) => out.push((k.clone(), text(v)?)),
        (Some(_), None) => return Err("set needs a value next to the key".into()),
        (None, Some(_)) => return Err("set needs a key next to the value".into()),
        (Some(_), Some(_)) => return Err("set needs the key as text".into()),
        (None, None) if out.is_empty() => return Err("set needs a key and value, or values".into()),
        _ => {}
    }
    Ok(out)
}

pub fn settings(key: &str, value: &str) -> Result<Vec<Override>, String> {
    let flag = format!("set {key}");
    let make = |k: &str, v: &str| overrides::make(k, v, &flag);
    let short = match normalize(key).as_str() {
        "style" => Some("appearance.style"),
        "preset" => Some(crate::ui::settings::PRESET_KEY),
        "renderer" => Some("appearance.renderer"),
        "offset" => Some("sync.offsetMs"),
        "player" => return Ok(vec![make("player.mode", "fixed")?, make("player.target", value)?]),
        "nocontrols" | "controls" => return Err(CONTROLS_HINT.into()),
        _ => None,
    };
    if let Some(k) = short {
        return Ok(vec![make(k, value)?]);
    }
    if !key.contains('.') {
        return Err(format!("unknown widget option or setting “{key}”"));
    }
    let o = make(key, value)?;
    if o.key.starts_with("controls.") {
        return Err(CONTROLS_HINT.into());
    }
    Ok(vec![o])
}

fn layer(pairs: &[(&str, &str, bool)]) -> Vec<Override> {
    pairs.iter().filter(|(_, _, wanted)| *wanted).filter_map(|(k, v, _)| overrides::make(k, v, "widget").ok()).collect()
}

pub fn defaults(opts: &Options) -> Vec<Override> {
    let auto = |part: Part| opts.part(part) == Show::Auto;
    layer(&[
        ("appearance.showHeader", "off", !auto(Part::Cover) && !auto(Part::Title)),
        ("appearance.albumArt", "off", !auto(Part::Cover)),
        ("appearance.showProgress", "off", !auto(Part::Progress)),
        ("appearance.showStatus", "off", true),
        ("appearance.background", "none", true),
    ])
}

pub fn forced(opts: &Options) -> Vec<Override> {
    let is = |part: Part, show: Show| opts.part(part) == show;
    layer(&[
        ("controls.enabled", "off", opts.interactive == Input::Off),
        ("appearance.albumArt", "on", is(Part::Cover, Show::On)),
        ("desktop.animatedCovers.enabled", "on", is(Part::AnimatedCover, Show::On)),
        ("desktop.animatedCovers.enabled", "off", is(Part::AnimatedCover, Show::Off)),
        ("appearance.sourceInHeader", "on", is(Part::Source, Show::On)),
        ("appearance.sourceInHeader", "off", is(Part::Source, Show::Off)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requests_parse_with_their_fields() {
        let r: Request = serde_json::from_value(json!({"cmd": "geometry", "content": [0, 10, 300, 80], "opacity": 0.5})).unwrap();
        let Request::Geometry(map) = r else { panic!() };
        let g = geometry(&map, &Geometry::default()).unwrap();
        assert_eq!(g.content, Some([0.0, 10.0, 300.0, 80.0]));
        assert_eq!(g.opacity, 0.5);
        let reset = geometry(json!({"content": null, "clip": {"x": 1, "y": 2, "width": 3, "height": 4}}).as_object().unwrap(), &g).unwrap();
        assert_eq!(reset.content, None);
        assert_eq!(reset.clip, Some([1.0, 2.0, 3.0, 4.0]));
        assert!(geometry(json!({"opacity": 2}).as_object().unwrap(), &g).is_err());
        assert!(geometry(json!({"nope": 1}).as_object().unwrap(), &g).is_err());
        assert!(matches!(serde_json::from_value::<Request>(json!({"cmd": "hide"})).unwrap(), Request::Hide));
        let set = json!({"key": "font-size", "value": 30, "values": {"italic": true}});
        let p = pairs(set.as_object().unwrap()).unwrap();
        assert!(p.contains(&("font-size".into(), "30".into())) && p.contains(&("italic".into(), "on".into())));
        assert!(pairs(json!({}).as_object().unwrap()).is_err());
    }

    #[test]
    fn settings_reach_the_core_but_never_the_controls() {
        assert_eq!(settings("style", "flow").unwrap()[0].key, "appearance.style");
        assert_eq!(settings("player", "spotify").unwrap().len(), 2);
        assert!(settings("controls.enabled", "on").is_err());
        assert!(settings("no-controls", "off").is_err());
        assert!(settings("appearance.fontScale", "99").is_err());
        assert!(settings("bogus", "1").is_err());
        assert_eq!(defaults(&Options::default()).len(), 5);
        assert_eq!(forced(&Options::default()).len(), 1);
    }

    #[test]
    fn parts_reach_the_settings_they_need() {
        let mut o = Options::default();
        o.set("full", "on").unwrap();
        o.set("interactive", "on").unwrap();
        assert_eq!(defaults(&o).len(), 2);
        assert!(forced(&o).is_empty());
        o.set("cover", "on").unwrap();
        o.set("animated-cover", "off").unwrap();
        o.set("source", "off").unwrap();
        let list = forced(&o);
        let found = |key: &str| list.iter().find(|f| f.key == key).map(|f| f.value.as_str());
        assert_eq!(found("appearance.albumArt"), Some("on"));
        assert_eq!(found("desktop.animatedCovers.enabled"), Some("off"));
        assert_eq!(found("appearance.sourceInHeader"), Some("off"));
        assert_eq!(found("controls.enabled"), None);
    }
}
