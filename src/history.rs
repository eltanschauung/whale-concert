use gtk::prelude::*;
use gtk::{gio, glib};
use rusqlite::{Connection, params};
use std::{os::unix::fs::OpenOptionsExt, path::PathBuf, sync::mpsc, time::SystemTime};

pub struct Event {
    pub at: SystemTime,
    pub channel: &'static str,
    pub level: i32,
}

pub(crate) fn vlc(bus: &gio::DBusConnection) -> Option<glib::VariantDict> {
    let reply = bus
        .call_sync(
            Some("org.mpris.MediaPlayer2.vlc"),
            "/org/mpris/MediaPlayer2",
            "org.freedesktop.DBus.Properties",
            "GetAll",
            Some(&("org.mpris.MediaPlayer2.Player",).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            300,
            gio::Cancellable::NONE,
        )
        .ok()?;
    Some(glib::VariantDict::new(Some(&reply.child_value(0))))
}

pub fn run(
    dir: PathBuf,
    events: mpsc::Receiver<Option<Event>>,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("volume.sqlite3");
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)?;
    let db = Connection::open(path)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS volume_events(
        id INTEGER PRIMARY KEY, changed_at_ms INTEGER NOT NULL,
        channel TEXT NOT NULL, level_percent INTEGER NOT NULL,
        vlc_volume_percent REAL, song TEXT, artist TEXT, position_ms INTEGER
    )",
    )?;
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok();
    let mut insert = db.prepare(
        "INSERT INTO volume_events
        (changed_at_ms,channel,level_percent,vlc_volume_percent,song,artist,position_ms)
        VALUES (?,?,?,?,?,?,?)",
    )?;
    while let Ok(Some(event)) = events.recv() {
        let state = bus.as_ref().and_then(vlc).unwrap_or_default();
        let volume = state
            .lookup::<f64>("Volume")
            .ok()
            .flatten()
            .map(|v| v * 100.);
        let pos = state
            .lookup::<i64>("Position")
            .ok()
            .flatten()
            .map(|p| p / 1000);
        let meta = state
            .lookup_value("Metadata", None)
            .map(|v| glib::VariantDict::new(Some(&v)))
            .unwrap_or_default();
        let song = meta
            .lookup::<String>("xesam:title")
            .ok()
            .flatten()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let url = meta.lookup::<String>("xesam:url").ok()??;
                gio::File::for_uri(&url)
                    .basename()?
                    .into_os_string()
                    .into_string()
                    .ok()
            });
        let artist = meta
            .lookup::<Vec<String>>("xesam:artist")
            .ok()
            .flatten()
            .map(|a| a.join(", "));
        let at = event.at.duration_since(SystemTime::UNIX_EPOCH)?.as_millis() as i64;
        if let Err(e) = insert.execute(params![
            at,
            event.channel,
            event.level,
            volume,
            song,
            artist,
            pos
        ]) {
            eprintln!("Failed to log volume change: {e}");
        }
    }
    Ok(())
}
