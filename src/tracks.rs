use gtk::gio::prelude::FileExt;
use gtk::{gio, glib};
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Track {
    key: String,
    since: Option<Instant>,
    sent: bool,
}
impl Track {
    fn playing(&mut self, key: String, now: Instant) -> bool {
        if self.key != key {
            *self = Self {
                key,
                ..Default::default()
            };
        }
        !self.sent && now.duration_since(*self.since.get_or_insert(now)) >= Duration::from_secs(3)
    }
}

fn clean(s: &str, limit: usize) -> String {
    let mut s = s.replace(['{', '}', '\n', '\r', '\t'], " ");
    s.retain(|ch| !ch.is_control());
    let s = s.trim();
    s[..s.floor_char_boundary(limit.min(s.len()))].to_owned()
}

struct Song {
    key: String,
    position_ms: u64,
    title: String,
    artist: String,
    playing: bool,
    art: String,
    url: String,
}

fn metadata(bus: &gio::DBusConnection) -> Option<Song> {
    let state = crate::history::vlc(bus)?;
    let playing = state.lookup::<String>("PlaybackStatus").ok()?? == "Playing";
    let meta = glib::VariantDict::new(Some(&state.lookup_value("Metadata", None)?));
    let url = meta
        .lookup::<String>("xesam:url")
        .ok()
        .flatten()
        .unwrap_or_default();
    let id = meta
        .lookup_value("mpris:trackid", None)
        .map(|v| v.to_string())
        .unwrap_or_default();
    let mut title = meta
        .lookup::<String>("xesam:title")
        .ok()
        .flatten()
        .unwrap_or_default();
    if title.trim().is_empty() || title.contains("://") || title.starts_with('/') {
        if !url.starts_with("file:") {
            return None;
        }
        title = gio::File::for_uri(&url)
            .basename()?
            .file_stem()?
            .to_str()?
            .to_owned();
    }
    let title = clean(&title, 92);
    if title.is_empty() {
        return None;
    }
    let artist = meta
        .lookup::<Vec<String>>("xesam:artist")
        .ok()
        .flatten()
        .unwrap_or_default();
    let artist = clean(&artist.join(", "), 58);
    let art = meta
        .lookup::<String>("mpris:artUrl")
        .ok()
        .flatten()
        .unwrap_or_default();
    Some(Song {
        key: format!("{id}\n{url}\n{title}"),
        position_ms: state
            .lookup::<i64>("Position")
            .ok()
            .flatten()
            .unwrap_or(0)
            .max(0) as u64
            / 1000,
        title,
        artist,
        playing,
        art,
        url,
    })
}

// Only the title, artist and palette name leave the PC. Never interpolate tags into shell commands.
const POST: &str = r#"exec python3 -c '
import os,sys,tempfile,time
d=os.path.expanduser("~/Steam/steamapps/common/Team Fortress 2 Dedicated Server/tf/addons/sourcemod/data")
body=sys.stdin.buffer.read(256)
if not body or body.count(b"\n")!=3: sys.exit(1)
with tempfile.NamedTemporaryFile(dir=d,delete=False) as f:
    f.write((str(int(time.time()))+"\n").encode()+body)
os.replace(f.name,os.path.join(d,"source_micspam.track"))
'"#;

fn post(title: &str, artist: &str, color: &str) -> bool {
    let Ok(mut child) = Command::new("ssh")
        .args([
            "-T",
            "-oBatchMode=yes",
            "-oStrictHostKeyChecking=yes",
            "-oConnectTimeout=4",
            "-oServerAliveInterval=2",
            "-oServerAliveCountMax=2",
            "-oClearAllForwardings=yes",
            "kogasa@kogasa.tf",
            POST,
        ])
        .stdin(Stdio::piped())
        .spawn()
    else {
        return false;
    };
    let wrote = writeln!(child.stdin.take().unwrap(), "{title}\n{artist}\n{color}").is_ok();
    child.wait().is_ok_and(|s| s.success()) && wrote
}

pub fn watch(
    stop: mpsc::Receiver<()>,
    transmitting: std::sync::Arc<std::sync::atomic::AtomicBool>,
    boundaries: mpsc::Sender<Instant>,
) {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return;
    };
    let mut track = Track::default();
    let mut previous = None;
    while matches!(
        stop.recv_timeout(Duration::from_millis(250)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ) {
        if !transmitting.load(std::sync::atomic::Ordering::Acquire) {
            track.since = None;
            previous = None;
            continue;
        }
        let Some(Song {
            key,
            position_ms,
            title,
            artist,
            playing,
            art,
            url,
        }) = metadata(&bus)
        else {
            track.since = None;
            continue;
        };
        if !playing {
            track.since = None;
            continue;
        }
        // Metadata (especially artwork/title) can change without a new track.
        let identity = key.rsplit_once('\n').unwrap().0;
        if previous.as_deref() != Some(identity) {
            if previous.is_some() && position_ms < 1000 {
                let _ = boundaries.send(Instant::now() - Duration::from_millis(position_ms));
            }
            previous = Some(identity.to_owned());
        }
        if track.playing(key, Instant::now()) {
            let color = crate::cover::color(&art, &url);
            if !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                return;
            }
            if transmitting.load(std::sync::atomic::Ordering::Acquire)
                && metadata(&bus).is_some_and(|s| s.playing && s.key == track.key)
            {
                track.sent = post(&title, &artist, color);
            }
            track.since = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skip_pause_and_repeat() {
        let mut t = Track::default();
        let start = Instant::now();
        let mut tick = |k: &str, ms| t.playing(k.into(), start + Duration::from_millis(ms));
        assert!(!tick("first", 0));
        assert!(!tick("second", 2900));
        assert!(!tick("second", 5899));
        assert!(tick("second", 5900));
        t.sent = true;
        t.since = None;
        assert!(!t.playing("second".into(), start + Duration::from_secs(12)));
        assert!(!t.playing("third".into(), start + Duration::from_secs(13)));
        t.since = None;
        assert!(!t.playing("third".into(), start + Duration::from_secs(18)));
        assert_eq!(clean(" 良い\n{gold} ", 7), "良い ");
    }
}
