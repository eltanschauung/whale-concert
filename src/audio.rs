use serde_json::Value;
use std::{collections::HashMap, process::Command, thread, time::Duration};

type Result<T> = std::result::Result<T, String>;
const BUS: &str = "whale_concert_bus";
const MIC: &str = "whale_concert_mic";
const TAP: &str = "whale_concert_bus.monitor";
fn pa(args: &[&str]) -> Result<String> {
    let out = Command::new("timeout")
        .args(["3", "pactl"])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "pactl {} failed ({})",
            args[0],
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn list(kind: &str) -> Result<Vec<Value>> {
    serde_json::from_str(&pa(&["-f", "json", "list", kind])?).map_err(|e| e.to_string())
}
fn matches_stream(p: &Value, play: bool) -> bool {
    let val = |k: &str| p[k].as_str().unwrap_or("").to_ascii_lowercase();
    let binary = val("application.process.binary");
    let app = val("application.name");
    if play {
        binary == "vlc"
            || val("application.id") == "org.videolan.vlc"
            || app.starts_with("vlc media player")
    } else {
        matches!(
            binary.as_str(),
            "tf_linux64" | "tf_linux" | "tf_win64.exe" | "tf.exe"
        ) || matches!(
            app.as_str(),
            "team fortress 2" | "team fortress 2 - 64 bit" | "tf_linux64"
        ) || (matches!(binary.as_str(), "steam" | "steamwebhelper") && app == "steam voice")
    }
}
fn steam_game(r: &Value) -> bool {
    let p = &r["properties"];
    p["application.process.binary"] == "steam"
        && p["application.name"] == "steam"
        && p["media.name"] == "Capture Stream"
        && r["sample_specification"] == "s16le 1ch 24000Hz"
}
fn devices(play: bool) -> Result<HashMap<u64, String>> {
    let rows = pa(&["list", "short", if play { "sinks" } else { "sources" }])?;
    Ok(rows
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.parse().ok()?, parts.next()?.to_owned()))
        })
        .collect())
}
fn wait_for(play: bool, name: &str) -> Result<()> {
    for _ in 0..20 {
        if devices(play)?.values().any(|v| v == name) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(40));
    }
    Err(format!("Audio device {name} did not appear"))
}
fn module(args: &[&str]) -> Result<String> {
    let id = pa(args)?;
    id.parse::<u32>().map_err(|_| "Missing module ID")?;
    Ok(id)
}
fn mix_input(source: &str, label: &str) -> Result<String> {
    module(&[
        "load-module",
        "module-loopback",
        &format!("source={source}"),
        "sink=whale_concert_mix",
        "source_dont_move=true",
        "sink_dont_move=true",
        "latency_msec=20",
        &format!("sink_input_properties=media.name=Whale_Concert_{label}"),
    ])
}
fn set_gain(module: &str, percent: f64) -> Result<()> {
    for _ in 0..15 {
        if let Some(index) = list("sink-inputs")?
            .iter()
            .find(|r| {
                r["owner_module"] == module
                    || r["owner_module"]
                        .as_u64()
                        .is_some_and(|n| n.to_string() == module)
            })
            .and_then(|r| r["index"].as_u64())
        {
            pa(&[
                "set-sink-input-volume",
                &index.to_string(),
                &format!("{percent:.3}%"),
            ])?;
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    Err("Mixer input did not appear".into())
}
fn owned(line: &str) -> bool {
    let mut f = line.split('\t');
    f.next();
    let kind = f.next().unwrap_or("");
    let args = f.next().unwrap_or("");
    match kind {
        "module-null-sink" => {
            args.starts_with("sink_name=whale_concert_bus ")
                || args.starts_with("sink_name=whale_concert_mix ")
        }
        "module-remap-source" => {
            args.starts_with("master=whale_concert_bus.monitor source_name=whale_concert_mic ")
                || args
                    .starts_with("master=whale_concert_mix.monitor source_name=whale_concert_mic ")
        }
        "module-loopback" => {
            args.starts_with("source=whale_concert_bus.monitor ")
                && args.contains("Whale_Concert_Monitor")
                || args.contains(" sink=whale_concert_mix ")
                    && (args.ends_with("media.name=Whale_Concert_Music")
                        || args.ends_with("media.name=Whale_Concert_Input"))
        }
        _ => false,
    }
}
// Recover only our own modules if the previous process died without closing.
fn cleanup_modules() -> Result<()> {
    let mut errors = vec![];
    let lines = pa(&["list", "short", "modules"])?;
    for l in lines.lines().rev().filter(|l| owned(l)) {
        let id = l.split('\t').next().unwrap();
        if id.parse::<u32>().is_ok()
            && let Err(e) = pa(&["unload-module", id])
        {
            errors.push(e)
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(", "))
    }
}
#[derive(Default)]
pub struct Route {
    originals: HashMap<(bool, u64), String>,
    monitor: Option<String>,
    input: Option<(String, String)>,
    music: String,
    levels: [Option<f64>; 2],
    broadcast: Option<crate::broadcast::Broadcast>,
    closed: bool,
    game: bool,
    links: crate::links::Links,
}
impl Route {
    pub fn start(
        remote: bool,
        cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Self> {
        cleanup_modules()?;
        let mut route = Self::default();
        module(&[
            "load-module",
            "module-null-sink",
            "sink_name=whale_concert_bus",
            "sink_properties=device.description=Whale_Concert_Bus",
            "rate=48000",
            "channels=2",
        ])?;
        wait_for(true, BUS)?;
        // Keep local monitoring upstream of the microphone mix.
        module(&[
            "load-module",
            "module-null-sink",
            "sink_name=whale_concert_mix",
            "sink_properties=device.description=Whale_Concert_Mix",
            "rate=48000",
            "channels=2",
        ])?;
        wait_for(true, "whale_concert_mix")?;
        route.music = mix_input(TAP, "Music")?;
        if remote {
            route.broadcast = Some(crate::broadcast::Broadcast::start(cancelled)?);
            return Ok(route);
        }
        module(&[
            "load-module",
            "module-remap-source",
            "master=whale_concert_mix.monitor",
            "source_name=whale_concert_mic",
            "source_properties=device.description=Whale_Concert_Mic",
        ])?;
        wait_for(false, MIC)?;
        pa(&["set-source-volume", MIC, "100%"])?;
        Ok(route)
    }
    pub fn music_level(&mut self, level: f64) -> Result<()> {
        if self.levels[0] != Some(level) {
            set_gain(&self.music, level)?;
            self.levels[0] = Some(level);
        }
        Ok(())
    }
    pub fn settings(&mut self, monitor: bool, level: f64, mic: bool, voice: i32) -> Result<()> {
        let voice = f64::from(voice);
        let source = if mic && self.broadcast.is_none() {
            Some(pa(&["get-default-source"])?)
        } else {
            None
        };
        if self.input.as_ref().map(|(name, _)| name) != source.as_ref() {
            if let Some((_, id)) = &self.input {
                pa(&["unload-module", id])?;
                self.input = None;
                self.levels[1] = None;
            }
            if let Some(name) = source {
                if name.is_empty()
                    || name.ends_with(".monitor")
                    || name.starts_with("whale_concert_")
                {
                    return Err("Select a microphone as the default input in KDE.".into());
                }
                let id = mix_input(&name, "Input")?;
                self.input = Some((name, id));
            }
        }
        self.music_level(level)?;
        if let Some((_, id)) = &self.input
            && self.levels[1] != Some(voice)
        {
            set_gain(id, voice)?;
            self.levels[1] = Some(voice);
        }
        if monitor && self.monitor.is_none() {
            let sink = pa(&["get-default-sink"])?;
            if sink == BUS || sink == "whale_concert_mix" {
                return Err("Select your speakers as the default output".into());
            }
            self.monitor = Some(module(&[
                "load-module",
                "module-loopback",
                "source=whale_concert_bus.monitor",
                &format!("sink={sink}"),
                "latency_msec=35",
                "sink_input_properties=media.name=Whale_Concert_Monitor",
            ])?);
        } else if !monitor && let Some(id) = &self.monitor {
            pa(&["unload-module", id])?;
            self.monitor = None;
        }
        Ok(())
    }
    fn sync(&mut self, play: bool, restore: bool) -> Result<(bool, bool)> {
        let (kind, field, cmd, dest) = if play {
            ("sink-inputs", "sink", "move-sink-input", BUS)
        } else {
            ("source-outputs", "source", "move-source-output", MIC)
        };
        let rows = list(kind)?;
        if play {
            self.game = rows.iter().any(|r| {
                if r["properties"]["application.name"] == "tf_linux64" {
                    return true;
                }
                matches!(
                    r["properties"]["application.process.binary"].as_str(),
                    Some("tf_linux64" | "tf_linux" | "tf_win64.exe" | "tf.exe")
                )
            });
        }
        let mut found = false;
        let mut active = false;
        let mut devs = None;
        for r in &rows {
            let props = &r["properties"];
            let steam = !play && steam_game(r);
            if !matches_stream(props, play) && !(steam && (self.game || restore)) {
                continue;
            }
            let Some(id) = r["index"].as_u64() else {
                continue;
            };
            let serial = props["object.serial"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .unwrap_or(id);
            let key = (play, serial);
            if !play
                && (props["node.dont-reconnect"] == "true" || props["node.dont-reconnect"] == true)
            {
                if !restore
                    && (r["source"].is_null() || !self.originals.contains_key(&key))
                    && self.links.route(serial)?
                {
                    self.originals.insert(key, String::new());
                }
                found |= self.originals.contains_key(&key);
                continue;
            }
            if devs.is_none() {
                devs = Some(devices(play)?)
            }
            let names = devs.as_ref().unwrap();
            let Some(current) = r[field].as_u64().and_then(|i| names.get(&i)) else {
                continue;
            };
            if restore {
                if (current == dest || current == TAP)
                    && let Some(old) = self.originals.get(&key)
                    && names.values().any(|s| s == old)
                {
                    let _ = pa(&[cmd, &id.to_string(), old]);
                }
            } else {
                if current != dest {
                    if current != TAP {
                        self.originals.entry(key).or_insert_with(|| current.clone());
                    }
                    if let Err(error) = pa(&[cmd, &id.to_string(), dest]) {
                        // VLC can destroy its stream during a track transition.
                        if !list(kind)?.iter().any(|s| s["index"] == id) {
                            continue;
                        }
                        return Err(error);
                    }
                }
                found = true;
                active |= r["corked"] != true;
            }
        }
        Ok((found, active))
    }
    pub fn update(&mut self) -> Result<(&'static str, &'static str)> {
        let vlc = match self.sync(true, false)? {
            (_, true) => "Playing",
            (true, _) => "Connected",
            _ => "Waiting for audio",
        };
        let tf = if let Some(stream) = self.broadcast.as_mut() {
            stream.check()?
        } else if self.sync(false, false)?.0 {
            "Connected"
        } else {
            "Waiting for mic"
        };
        Ok((vlc, tf))
    }
    pub fn stop(mut self) -> Result<()> {
        self.broadcast.take();
        let restore = self.links.restore();
        let _ = self.sync(false, true);
        let _ = self.sync(true, true);
        let result = cleanup_modules();
        self.closed = result.is_ok();
        restore.and(result)
    }
}
impl Drop for Route {
    fn drop(&mut self) {
        self.broadcast.take();
        if !self.closed {
            let _ = self.links.restore();
            let _ = cleanup_modules();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn selection() {
        for bin in ["tf_linux64", "tf_linux", "tf_win64.exe"] {
            let v = json!({"application.process.binary":bin});
            assert!(matches_stream(&v, false));
            assert!(!matches_stream(&v, true));
        }
        assert!(matches_stream(
            &json!({"application.id":"org.VideoLAN.VLC"}),
            true
        ));
        for app in [
            "Firefox",
            "Discord",
            "Steam Voice Settings",
            "Steam",
            "VLC media player",
        ] {
            assert!(!matches_stream(&json!({"application.name":app}), false));
        }
    }
    #[test]
    fn scope() {
        assert!(!owned(
            "23\tmodule-null-sink\tsink_name=whale_concert_bus_other rate=48000"
        ));
        assert!(owned(
            "23\tmodule-null-sink\tsink_name=whale_concert_bus rate=48000"
        ));
    }
}
