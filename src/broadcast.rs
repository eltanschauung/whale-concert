// The only network transport is the user's authenticated SSH session. Capture
// starts after the remote process has connected to the private game socket.
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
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
    boundaries: Arc<Mutex<mpsc::Receiver<Instant>>>,
}
impl Broadcast {
    pub fn start(cancelled: Arc<AtomicBool>) -> Result<Self, String> {
        let watch = rtv::Watch::start()?;
        let (boundaries, transitions) = mpsc::channel();
        let boundaries_rx = Arc::new(Mutex::new(transitions));
        let stream = Stream::connect()?.capture(boundaries_rx.clone())?;
        let (stop, rx) = mpsc::channel();
        let transmitting = Arc::new(AtomicBool::new(true));
        let active = transmitting.clone();
        thread::spawn(move || crate::tracks::watch(rx, active, boundaries));
        Ok(Self {
            stream: Some(stream),
            watch,
            paused: None,
            tracks: Some(stop),
            cancelled,
            transmitting,
            boundaries: boundaries_rx,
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
                    let stream = stream.capture(self.boundaries.clone())?;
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

// Keep 300 ms for the VLC metadata poll. On a boundary insert 13 silent
// frames; the bridge suppresses these instead of transmitting them. Recover
// the extra latency gradually, never dropping a whole frame of the new song.
#[derive(Default)]
struct TrackBuffer {
    frames: std::collections::VecDeque<(Instant, [u8; 960])>,
    boundary: Option<Instant>,
    silence: usize,
    started: bool,
    consumed: usize,
}
impl TrackBuffer {
    fn push(
        &mut self,
        frame: [u8; 960],
        now: Instant,
        event: Option<Instant>,
    ) -> Option<[u8; 960]> {
        self.frames.push_back((now, frame));
        if let Some(at) = event {
            self.boundary = Some(at);
        }
        if self.frames.len() <= 15 {
            return None;
        }
        if self.boundary.is_some_and(|at| self.frames[0].0 >= at) {
            self.boundary = None;
            // Coalesce rapid skips rather than building up a long delay.
            if self.frames.len() < 30 {
                self.silence = 13;
            }
        }
        if self.silence > 0 {
            self.silence -= 1;
            // A repeated +/-1 LSB pattern stays inaudible on legacy bridges.
            let mut marker = [0; 960];
            for chunk in marker.chunks_exact_mut(4) {
                chunk.copy_from_slice(&[1, 0, 255, 255]);
            }
            return Some(marker);
        }
        if self.frames.len() == 16 && self.consumed == 0 {
            return Some(self.frames.pop_front().unwrap().1);
        }
        // Consume two extra samples per frame (~0.4%) while catching up.
        let mut out = [0; 960];
        let sample = |i: usize| {
            let pos = self.consumed + i;
            let data = &self.frames[pos / 480].1;
            let j = pos % 480 * 2;
            i16::from_le_bytes([data[j], data[j + 1]]) as i32
        };
        for (i, pair) in out.chunks_exact_mut(2).enumerate() {
            let pos = i * 482;
            let j = pos / 480;
            let frac = (pos % 480) as i32;
            let v = (sample(j) * (480 - frac) + sample(j + 1) * frac) / 480;
            pair.copy_from_slice(&(v as i16).to_le_bytes());
        }
        self.consumed += 482;
        while self.consumed >= 480 {
            self.frames.pop_front();
            self.consumed -= 480;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn track_boundary_retains_intro_and_recovers_reserve() {
        let mut queue = TrackBuffer::default();
        let start = Instant::now();
        let at = |i: u64| start + Duration::from_millis(i * 20);
        for i in 0..4000 {
            let frame = if i < 20 { [22; 960] } else { [33; 960] };
            let out = queue.push(frame, at(i), (i == 32).then(|| at(20)));
            match i {
                0..15 => assert!(out.is_none()),
                15..35 => assert_eq!(out.unwrap(), [22; 960]),
                35..48 => assert_eq!(out.unwrap()[..4], [1, 0, 255, 255]),
                _ => assert_eq!(out.unwrap(), [33; 960]),
            }
        }
        assert_eq!(queue.frames.len(), 15);
        assert_eq!(queue.consumed, 0);
        for i in 4000..4500 {
            queue.push([44; 960], at(i), (i % 25 == 0).then(|| at(i)));
            assert!(queue.frames.len() < 46);
        }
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
    fn capture(mut self, transitions: Arc<Mutex<mpsc::Receiver<Instant>>>) -> Result<Self, String> {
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
            let events = transitions.lock().unwrap();
            events.try_iter().for_each(drop);
            let mut audio = TrackBuffer::default();
            let mut frame = [0u8; 960];
            let mut last = std::time::Instant::now();
            while input.read_exact(&mut frame).is_ok() {
                let read = std::time::Instant::now();
                let Some(output) = audio.push(frame, read, events.try_iter().last()) else {
                    continue;
                };
                if sink.write_all(&output).is_err() {
                    break;
                }
                let sent = std::time::Instant::now();
                if audio.started && sent.duration_since(last) >= Duration::from_millis(120) {
                    eprintln!(
                        "SourceTV stall: capture/scheduling={}ms SSH write={}ms",
                        read.duration_since(last).as_millis(),
                        sent.duration_since(read).as_millis()
                    );
                }
                audio.started = true;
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
