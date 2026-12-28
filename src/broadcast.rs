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
# The game thread stops draining the socket during map loads.
s.settimeout(30)
os.write(1,b"READY")
while True:
    data=os.read(0,4096)
    if not data: break
    s.sendall(data)
'"#;
use crate::rtv::{self, Event};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
pub fn ssh(cmd: &str) -> Command {
    let mut ssh = Command::new("ssh");
    ssh.args([
        "-T",
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-oConnectTimeout=5",
        "-oServerAliveInterval=3",
        "-oServerAliveCountMax=2",
        "-oClearAllForwardings=yes",
        "kogasa@kogasa.tf",
        cmd,
    ]);
    ssh
}
pub struct Broadcast {
    stream: Option<Stream>,
    watch: rtv::Watch,
    paused: Option<rtv::Pause>,
    tracks: Option<mpsc::Sender<()>>,
    cancelled: Arc<AtomicBool>,
    transmitting: Arc<AtomicBool>,
}
impl Broadcast {
    pub fn start(cancelled: Arc<AtomicBool>) -> Result<Self, String> {
        let watch = rtv::Watch::start()?;
        let stream = Stream::connect()?.capture()?;
        let (stop, rx) = mpsc::channel();
        let transmitting = Arc::new(AtomicBool::new(true));
        let active = transmitting.clone();
        thread::spawn(move || crate::tracks::watch(rx, active));
        Ok(Self {
            stream: Some(stream),
            watch,
            paused: None,
            tracks: Some(stop),
            cancelled,
            transmitting,
        })
    }
    pub fn check(&mut self) -> Result<&'static str, String> {
        while let Some((event, received)) = self.watch.next()? {
            match event {
                Event::Pause(vote) if self.stream.is_some() => {
                    self.transmitting.store(false, Ordering::Release);
                    self.stream.take();
                    self.paused = Some(rtv::Pause::begin(vote)?);
                }
                Event::Join(vote)
                    if self
                        .paused
                        .as_ref()
                        .is_some_and(|p| p.matches(vote, received)) =>
                {
                    let pause = self.paused.take().unwrap();
                    pause.check_track()?;
                    let stream = Stream::connect()?;
                    if self.cancelled.load(Ordering::Acquire) {
                        return Err("Auto-resume cancelled.".into());
                    }
                    pause.check_track()?;
                    let stream = stream.capture()?;
                    pause.resume()?;
                    self.stream = Some(stream);
                    self.transmitting.store(true, Ordering::Release);
                }
                _ => {}
            }
        }
        if let Some(p) = &self.paused {
            p.check()?;
            return Ok(rtv::WAITING);
        }
        self.stream.as_mut().ok_or("No broadcast")?.check()?;
        Ok("Kogasa SourceTV")
    }
}
impl Drop for Broadcast {
    fn drop(&mut self) {
        self.tracks.take();
        self.stream.take();
    }
}

struct Stream {
    ssh: Child,
    capture: Option<Child>,
    pump: Option<thread::JoinHandle<()>>,
}
impl Stream {
    fn connect() -> Result<Self, String> {
        let ssh = ssh(RECEIVER)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut live = Self {
            ssh,
            capture: None,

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
        Ok(live)
    }
    fn capture(mut self) -> Result<Self, String> {
        let live = &mut self;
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
            let mut last = std::time::Instant::now();
            while input.read_exact(&mut frame).is_ok() {
                let read = std::time::Instant::now();
                if sink.write_all(&frame).is_err() {
                    break;
                }
                let sent = std::time::Instant::now();
                if sent.duration_since(last) >= Duration::from_millis(120) {
                    eprintln!(
                        "SourceTV stall: capture/scheduling={}ms SSH write={}ms",
                        read.duration_since(last).as_millis(),
                        sent.duration_since(read).as_millis()
                    );
                }
                last = sent;
            }
        }));
        Ok(self)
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
impl Drop for Stream {
    fn drop(&mut self) {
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
