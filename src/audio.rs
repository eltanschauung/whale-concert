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
        ) || matches!(app.as_str(), "team fortress 2" | "team fortress 2 - 64 bit")
            || (matches!(binary.as_str(), "steam" | "steamwebhelper") && app == "steam voice")
    }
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
fn owned(line: &str) -> bool {
    let mut f = line.split('\t');
    f.next();
    let kind = f.next().unwrap_or("");
    let args = f.next().unwrap_or("");
    match kind {
        "module-null-sink" => args.starts_with("sink_name=whale_concert_bus "),
        "module-remap-source" => {
            args.starts_with("master=whale_concert_bus.monitor source_name=whale_concert_mic ")
        }
        "module-loopback" => {
            args.starts_with("source=whale_concert_bus.monitor ")
                && args.contains("Whale_Concert_Monitor")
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
    level: Option<i32>,
    closed: bool,
}
impl Route {
    pub fn start() -> Result<Self> {
        cleanup_modules()?;
        let route = Self::default();
        module(&[
            "load-module",
            "module-null-sink",
            "sink_name=whale_concert_bus",
            "sink_properties=device.description=Whale_Concert_Bus",
            "rate=48000",
            "channels=2",
        ])?;
        wait_for(true, BUS)?;
        module(&[
            "load-module",
            "module-remap-source",
            "master=whale_concert_bus.monitor",
            "source_name=whale_concert_mic",
            "source_properties=device.description=Whale_Concert_Mic",
        ])?;
        wait_for(false, MIC)?;
        Ok(route)
    }
    pub fn settings(&mut self, monitor: bool, level: i32) -> Result<()> {
        if self.level != Some(level) {
            pa(&["set-source-volume", MIC, &format!("{level}%")])?;
            self.level = Some(level);
        }
        if monitor && self.monitor.is_none() {
            let sink = pa(&["get-default-sink"])?;
            if sink == BUS {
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
        let mut found = false;
        let mut active = false;
        let mut devs = None;
        for r in &rows {
            let props = &r["properties"];
            if !matches_stream(props, play) {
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
        let tf = if self.sync(false, false)?.0 {
            "Connected"
        } else {
            "Waiting for mic"
        };
        Ok((vlc, tf))
    }
    pub fn stop(mut self) -> Result<()> {
        let _ = self.sync(false, true);
        let _ = self.sync(true, true);
        let result = cleanup_modules();
        self.closed = result.is_ok();
        result
    }
}
impl Drop for Route {
    fn drop(&mut self) {
        if !self.closed {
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
