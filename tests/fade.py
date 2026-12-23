"""Exercise KDE shortcut delivery in a private D-Bus and PipeWire session."""
import json, os, sqlite3, subprocess, time
from pathlib import Path
from gi.repository import Gio, GLib

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
service = "org.kde.kglobalaccel"
bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus",
              "org.freedesktop.DBus", "RequestName", GLib.Variant("(su)", (service, 4)),
              None, 0, 1000, None)
# The app subscribes before registration. Simulate KDE on this bus only.
app = subprocess.Popen(["target/release/whale-concert"], env=dict(os.environ, WHALE_CONCERT_START="1"))
def volume():
    rows = json.loads(subprocess.check_output(["pactl", "-f", "json", "list", "sink-inputs"]))
    r = next(r for r in rows if r["properties"].get("media.name") == "Whale_Concert_Music")
    return r["volume"]["front-left"]["value"] * 100 / 65536

def press(action):
    bus.emit_signal(None, "/component/whaleconcert", service+".Component",
                    "globalShortcutPressed", GLib.Variant("(ssx)", ("whaleconcert", action, 0)))
    bus.flush_sync(None)

try:
    time.sleep(3)
    assert abs(volume()-85)<0.02
    for keys, target in [(["levelUp","levelUp"],95),(["levelDown"],90),(["levelDown","levelUp"],90)]:
        start=time.monotonic()
        press(keys[0])
        readings=[]
        sent=False
        while (t:=time.monotonic()-start)<len(keys)+.25:
            if len(keys)==2 and t>=.4 and not sent:
                press(keys[1])
                sent=True
            readings.append((round(t,3),round(volume(),3)))
            time.sleep(.035)
        print(keys,readings[::5],readings[-1],flush=True)
        assert len(set(v for _,v in readings))>10
        assert abs(readings[-1][1]-target)<.02
        assert abs(min(readings,key=lambda r:abs(r[0]-(len(keys)-.2)))[1]-target)>.1
    db=sqlite3.connect(Path(os.environ["XDG_CONFIG_HOME"])/"whale-concert/volume.sqlite3")
    assert db.execute("select level_percent from volume_events order by id").fetchall()==[(90,),(95,),(90,),(85,),(90,)]
finally:
    app.terminate()
    app.wait(timeout=5)
