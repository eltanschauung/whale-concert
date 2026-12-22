// The only network transport is the user's authenticated SSH session. Capture
// starts after the remote process has connected to the private game socket.
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

const RECEIVER: &str = r#"exec python3 -u -c '
import os,socket
s=socket.socket(socket.AF_UNIX)
s.settimeout(5)
s.connect(os.path.expanduser("~/.local/state/whale-concert/micspam-27015.sock"))
os.write(1,b"READY")
while True:
    data=os.read(0,4096)
    if not data: break
    s.sendall(data)
'"#;
pub struct Broadcast {
    ssh: Child,
    tracks: Option<mpsc::Sender<()>>,
    capture: Option<Child>,
    pump: Option<thread::JoinHandle<()>>,
}
impl Broadcast {
    pub fn start() -> Result<Self, String> {
        let ssh = Command::new("ssh")
            .args([
                "-T",
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oConnectTimeout=5",
                "-oServerAliveInterval=3",
                "-oServerAliveCountMax=2",
                "-oClearAllForwardings=yes",
                "kogasa@kogasa.tf",
                RECEIVER,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut live = Self {
            ssh,
            capture: None,
            tracks: None,
            pump: None,
        };
        let mut output = live.ssh.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut ready = [0; 5];
            let _ = tx.send(output.read_exact(&mut ready).is_ok() && &ready == b"READY");
        });
        if rx.recv_timeout(Duration::from_secs(8)) != Ok(true) {
            return Err("Kogasa unavailable. Check SSH and the SourceTV plugin.".into());
        }
        let mut capture = Command::new("parec")
            .args([
                "--device=whale_concert_mix.monitor",
                "--client-name=Whale Concert",
                "--property=node.dont-reconnect=true",
                "--property=node.dont-move=true",
                "--raw",
                "--rate=24000",
                "--channels=1",
                "--format=s16le",
                "--latency-msec=30",
                "--process-time-msec=10",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut input = capture.stdout.take().unwrap();
        let mut sink = live.ssh.stdin.take().unwrap();
        live.capture = Some(capture);
        live.pump = Some(thread::spawn(move || {
            let mut frame = [0u8; 960];
            while input.read_exact(&mut frame).is_ok() && sink.write_all(&frame).is_ok() {}
        }));
        let (stop, rx) = mpsc::channel();
        live.tracks = Some(stop);
        thread::spawn(move || crate::tracks::watch(rx));
        Ok(live)
    }
    pub fn check(&mut self) -> Result<(), String> {
        if matches!(self.ssh.try_wait(), Ok(None))
            && self.pump.as_ref().is_some_and(|p| !p.is_finished())
        {
            Ok(())
        } else {
            Err("SourceTV disconnected. Start again to reconnect.".into())
        }
    }
}
impl Drop for Broadcast {
    fn drop(&mut self) {
        self.tracks.take();
        if let Some(mut c) = self.capture.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = self.ssh.kill();
        let _ = self.ssh.wait();
        if let Some(t) = self.pump.take() {
            let _ = t.join();
        }
    }
}
