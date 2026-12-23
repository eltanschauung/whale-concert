// The existing authenticated server publishes only a vote nonce and event type.
// Start with the current value as a baseline: never act on a previous session.
use gtk::{gio, glib, prelude::*};
use std::{
    io::{BufRead, BufReader},
    process::{Child, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const WATCH: &str = r#"exec python3 -u -c '
import os,select
path=os.path.expanduser("~/Steam/steamapps/common/Team Fortress 2 Dedicated Server/tf/addons/sourcemod/data/source_micspam.rtv")
def read():
    try:
        with open(path,"rb") as f: return f.read(48).strip()
    except FileNotFoundError: return b""
last=read()
print("READY")
while not select.select([0],[],[],0.15)[0]:
    event=read()
    if event!=last:
        last=event
        if event: os.write(1,event+b"\n")
'"#;

#[derive(Debug, PartialEq)]
pub enum Event {
    Pause(u32),
    Join(u32),
}
fn parse(line: &str) -> Option<Event> {
    let (action, token) = line.split_once(' ')?;
    let id = token.parse().ok()?;
    match action {
        "pause" => Some(Event::Pause(id)),
        "join" => Some(Event::Join(id)),
        _ => None,
    }
}
pub struct Watch {
    process: Child,
    events: mpsc::Receiver<(Event, Instant)>,
}
impl Watch {
    pub fn start() -> Result<Self, String> {
        let mut process = crate::broadcast::ssh(WATCH)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut lines = BufReader::new(process.stdout.take().unwrap()).lines();
        let (tx, events) = mpsc::channel();
        let (ready, start) = mpsc::channel();
        thread::spawn(move || {
            if !matches!(lines.next(),Some(Ok(s)) if s=="READY") {
                return;
            }
            let _ = ready.send(());
            for line in lines.map_while(Result::ok) {
                if let Some(event) = parse(&line)
                    && tx.send((event, Instant::now())).is_err()
                {
                    break;
                }
            }
        });
        let watcher = Self { process, events };
        start
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| "Kogasa RTV listener unavailable.".to_string())?;
        Ok(watcher)
    }
    pub fn next(&self) -> Result<Option<(Event, Instant)>, String> {
        match self.events.try_recv() {
            Ok(x) => Ok(Some(x)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(_) => Err("Kogasa RTV listener disconnected.".into()),
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.process.stdin.take();
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

pub const WAITING: &str = "Waiting for team";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const LIMIT: Duration = Duration::from_secs(120);
pub struct Pause {
    vote: u32,
    start: Instant,
    player: gio::DBusProxy,
    track: String,
}
fn state(player: &gio::DBusProxy) -> Option<(String, String)> {
    let reply = player
        .call_sync(
            "org.freedesktop.DBus.Properties.GetAll",
            Some(&(PLAYER,).to_variant()),
            gio::DBusCallFlags::NO_AUTO_START,
            600,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let state = glib::VariantDict::new(Some(&reply.child_value(0)));
    let status = state.lookup::<String>("PlaybackStatus").ok()??;
    let meta = glib::VariantDict::new(Some(&state.lookup_value("Metadata", None)?));
    let id = meta.lookup_value("mpris:trackid", None)?.to_string();
    let url = meta
        .lookup::<String>("xesam:url")
        .ok()
        .flatten()
        .unwrap_or_default();
    Some((status, format!("{id}\n{url}")))
}
fn control(player: &gio::DBusProxy, method: &str) -> Result<(), String> {
    player
        .call_sync(
            method,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            800,
            gio::Cancellable::NONE,
        )
        .map(|_| ())
        .map_err(|e| format!("VLC {method} failed: {e}"))
}
fn eligible(expected: u32, id: u32, elapsed: Duration) -> bool {
    expected == id && elapsed <= LIMIT
}
impl Pause {
    pub fn begin(vote: u32) -> Result<Self, String> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
            .map_err(|e| e.to_string())?;
        let owner = bus
            .call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetNameOwner",
                Some(&("org.mpris.MediaPlayer2.vlc",).to_variant()),
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                600,
                gio::Cancellable::NONE,
            )
            .map_err(|_| "RTV stopped the broadcast. VLC unavailable.")?
            .child_get::<String>(0);
        let player = gio::DBusProxy::new_sync(
            &bus,
            gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES
                | gio::DBusProxyFlags::DO_NOT_CONNECT_SIGNALS,
            None,
            Some(&owner),
            PATH,
            PLAYER,
            gio::Cancellable::NONE,
        )
        .map_err(|e| e.to_string())?;
        let Some((status, track)) = state(&player) else {
            return Err("RTV stopped the broadcast. No VLC track found.".into());
        };
        if status != "Playing" {
            return Err("RTV stopped the broadcast. VLC was already idle.".into());
        }
        control(&player, "Pause")?;
        Ok(Self {
            vote,
            start: Instant::now(),
            player,
            track,
        })
    }
    pub fn matches(&self, id: u32, received: Instant) -> bool {
        received >= self.start && eligible(self.vote, id, received.duration_since(self.start))
    }
    pub fn check(&self) -> Result<(), String> {
        if self.start.elapsed() > LIMIT {
            return Err("RTV wait expired. VLC remains paused.".into());
        }
        self.check_track()
    }
    pub fn check_track(&self) -> Result<(), String> {
        if !matches!(state(&self.player), Some((status, key)) if status == "Paused" && key == self.track)
        {
            return Err("VLC playback changed. Auto-resume cancelled.".into());
        }
        Ok(())
    }
    pub fn resume(self) -> Result<(), String> {
        // The event arrival time qualifies the join, including when SSH setup
        // finishes a little after the deadline.
        self.check_track()?;
        control(&self.player, "Play")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_matching_vote_in_window() {
        assert_eq!(parse("pause 42"), Some(Event::Pause(42)));
        assert_eq!(parse("join 42"), Some(Event::Join(42)));
        assert_eq!(parse("join 42 extra"), None);
        assert!(!eligible(41, 42, Duration::ZERO));
        assert!(eligible(42, 42, LIMIT));
        assert!(!eligible(42, 42, LIMIT + Duration::from_millis(1)));
    }
}
