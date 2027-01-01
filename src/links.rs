// Steam opens its legacy game capture with PA_STREAM_DONT_MOVE. Route the
// PipeWire ports directly. Save serials because the small numeric IDs get reused.
use serde_json::Value;
use std::{collections::HashMap, process::Command};
type Result<T> = std::result::Result<T, String>;

fn pw(tool: &str, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("timeout")
        .args(["3", tool])
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "{tool}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}
fn graph() -> Result<Vec<Value>> {
    serde_json::from_slice(&pw("pw-dump", &[])?).map_err(|e| e.to_string())
}
fn prop(obj: &Value) -> &Value {
    &obj["info"]["props"]
}
fn serial(obj: &Value) -> u64 {
    prop(obj)["object.serial"].as_u64().unwrap_or(u64::MAX)
}
fn id(obj: &Value) -> u64 {
    obj["id"].as_u64().unwrap_or(u64::MAX)
}
fn link(a: u64, b: u64) -> Result<()> {
    // PipeWire 1.0 (Ubuntu 24.04 / Mint 22) lacks pw-link --wait.
    // Confirm the replacement before disconnecting the previous source.
    pw("pw-link", &[&a.to_string(), &b.to_string()])?;
    for _ in 0..10 {
        if connected(&graph()?, a, b) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Err(format!("PipeWire did not connect ports {a} and {b}"))
}
fn disconnect(a: u64, b: u64) -> Result<()> {
    pw("pw-link", &["-d", &a.to_string(), &b.to_string()]).map(|_| ())
}
fn connected(g: &[Value], a: u64, b: u64) -> bool {
    g.iter()
        .any(|o| prop(o)["link.output.port"] == a && prop(o)["link.input.port"] == b)
}
#[derive(Default)]
pub struct Links {
    // Recording port -> (virtual port, original source ports)
    saved: HashMap<u64, (u64, Vec<u64>)>,
}
impl Links {
    pub fn route(&mut self, stream: u64) -> Result<bool> {
        let g = graph()?;
        let Some(node) = g
            .iter()
            .find(|o| serial(o) == stream && prop(o)["media.class"] == "Stream/Input/Audio")
        else {
            return Ok(false);
        };
        let mic = g
            .iter()
            .find(|o| {
                prop(o)["node.name"] == "whale_concert_mic"
                    && prop(o)["media.class"] == "Audio/Source"
            })
            .ok_or("Virtual microphone missing")?;
        let mut count = 0;
        for input in g
            .iter()
            .filter(|o| prop(o)["node.id"] == id(node) && prop(o)["port.direction"] == "in")
        {
            let channel = &prop(input)["audio.channel"];
            let Some(output) = g.iter().find(|o| {
                prop(o)["node.id"] == id(mic)
                    && prop(o)["port.direction"] == "out"
                    && prop(o)["audio.channel"] == *channel
            }) else {
                return Err("Unsupported Steam capture layout".into());
            };
            let old: Vec<_> = g
                .iter()
                .filter(|o| prop(o)["link.input.port"] == id(input))
                .filter_map(|o| {
                    g.iter()
                        .find(|p| p["id"] == prop(o)["link.output.port"] && id(p) != id(output))
                })
                .collect();
            if !connected(&g, id(output), id(input)) {
                link(id(output), id(input))?;
            }
            let entry = self
                .saved
                .entry(serial(input))
                .or_insert((serial(output), vec![]));
            for p in old {
                if !entry.1.contains(&serial(p)) {
                    entry.1.push(serial(p));
                }
                disconnect(id(p), id(input))?;
            }
            count += 1;
        }
        Ok(count > 0)
    }
    pub fn restore(&mut self) -> Result<()> {
        if self.saved.is_empty() {
            return Ok(());
        }
        let g = graph()?;
        let lookup = |s| g.iter().find(|p| serial(p) == s).map(id);
        for (&input, (mic, old)) in &self.saved {
            let (Some(i), Some(m)) = (lookup(input), lookup(*mic)) else {
                continue;
            };
            if !connected(&g, m, i) {
                continue;
            }
            for p in old.iter().filter_map(|s| lookup(*s)) {
                if !connected(&g, p, i) {
                    link(p, i)?;
                }
            }
            disconnect(m, i)?;
        }
        self.saved.clear();
        Ok(())
    }
}
