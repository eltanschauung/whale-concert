// Linux evdev, passive (no grab). The kernel filters out movement and other keys.
use std::{
    fs,
    io::{self, Read},
    os::fd::AsRawFd,
    sync::mpsc::Sender,
    thread,
    time::Duration,
};
const RIGHT: u16 = 0x111;
const WHEEL: u16 = 8;
#[derive(Default)]
struct Chord {
    down: bool,
    dropped: bool,
}
impl Chord {
    fn step(&mut self, kind: u16, code: u16, value: i32) -> i32 {
        match (kind, code) {
            (0, 3) => {
                self.dropped = true;
                self.down = false;
            }
            (0, 0) => self.dropped = false,
            _ if self.dropped => (),
            (1, RIGHT) => self.down = value != 0,
            (2, WHEEL) if self.down => return value.saturating_mul(5),
            _ => (),
        }
        0
    }
}
#[repr(C)]
struct Mask {
    kind: u32,
    len: u32,
    ptr: u64,
}
fn listen(file: &mut fs::File, tx: &Sender<i32>) -> io::Result<()> {
    for (kind, code) in [(0, 1), (1, RIGHT), (2, WHEEL)] {
        let mut bits = [0u8; 96];
        if kind == 0 {
            bits[0] = 6;
        } else {
            bits[code as usize / 8] = 1 << (code % 8);
        }
        let mask = Mask {
            kind,
            len: bits.len() as u32,
            ptr: bits.as_ptr() as u64,
        };
        // EVIOCSMASK copies input_mask and its bitset before returning.
        if unsafe { libc::ioctl(file.as_raw_fd(), 0x40104593, &mask) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let mut chord = Chord::default();
    let mut buf = [0u8; std::mem::size_of::<libc::input_event>()];
    loop {
        file.read_exact(&mut buf)?;
        // The final 8 bytes of input_event are type, code and signed value.
        let data = &buf[buf.len() - 8..];
        let delta = chord.step(
            u16::from_ne_bytes([data[0], data[1]]),
            u16::from_ne_bytes([data[2], data[3]]),
            i32::from_ne_bytes(data[4..].try_into().unwrap()),
        );
        if delta != 0 && tx.send(delta).is_err() {
            return Ok(());
        }
    }
}
pub fn start(tx: Sender<i32>) {
    thread::spawn(move || {
        loop {
            if let Ok(mut dev) = fs::File::open("/dev/input/whale-concert-mouse")
                && listen(&mut dev, &tx).is_ok()
            {
                break;
            }
            thread::sleep(Duration::from_secs(3));
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn right_plus_vertical_only() {
        let mut c = Chord::default();
        for (e, k, v, d) in [
            (2, 8, 1, 0),
            (1, 272, 1, 0),
            (2, 8, -1, 0),
            (1, RIGHT, 1, 0),
            (2, 11, 120, 0),
            (2, 8, 1, 5),
            (2, 8, -1, -5),
            (2, 8, 2, 10),
            (1, RIGHT, 0, 0),
            (2, 8, -1, 0),
            (1, RIGHT, 1, 0),
            (0, 3, 0, 0),
            (2, 8, 1, 0),
        ] {
            assert_eq!(c.step(e, k, v), d);
        }
    }
}
