//! Everything that talks to Linux about the terminal. This is the file to rewrite for Rattle.
//! It uses the kernel's own termios layout, not glibc's, to stay close to that.

use std::ffi::{c_int, c_ulong, c_void};

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn read(fd: c_int, buffer: *mut c_void, count: usize) -> isize;
}

const TCGETS: c_ulong = 0x5401;
const TCSETS: c_ulong = 0x5402;
const TIOCGWINSZ: c_ulong = 0x5413;

/// The kernel's `struct termios`: four u32 flags, a line byte, and 19 control bytes.
type Termios = [u8; 36];
const LFLAG: usize = 12;
const ISIG: u32 = 0o1;
const ICANON: u32 = 0o2;
const ECHO: u32 = 0o10;
const CC: usize = 17;
const VTIME: usize = 5;
const VMIN: usize = 6;

/// Keys arrive one by one and unechoed while this is alive.
pub struct RawMode {
    saved: Termios,
}

impl RawMode {
    pub fn enable() -> Option<RawMode> {
        let mut saved: Termios = [0; 36];
        if unsafe { ioctl(0, TCGETS, saved.as_mut_ptr()) } != 0 {
            return None;
        }
        let mut raw = saved;
        let mut flags = u32::from_ne_bytes([raw[LFLAG], raw[LFLAG + 1], raw[LFLAG + 2], raw[LFLAG + 3]]);
        flags &= !(ICANON | ECHO | ISIG);
        raw[LFLAG..LFLAG + 4].copy_from_slice(&flags.to_ne_bytes());
        // A read returns at once, with nothing if no key is waiting.
        raw[CC + VMIN] = 0;
        raw[CC + VTIME] = 0;
        if unsafe { ioctl(0, TCSETS, raw.as_ptr()) } != 0 {
            return None;
        }
        Some(RawMode { saved })
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        unsafe { ioctl(0, TCSETS, self.saved.as_ptr()) };
    }
}

/// Reads the keys that are waiting, without blocking. Returns how many bytes.
pub fn read_keys(buffer: &mut [u8]) -> usize {
    let count = unsafe { read(0, buffer.as_mut_ptr().cast(), buffer.len()) };
    if count > 0 { count as usize } else { 0 }
}

/// The terminal's size as (columns, rows).
pub fn size() -> (usize, usize) {
    let mut window = [0u8; 8];
    let ok = unsafe { ioctl(1, TIOCGWINSZ, window.as_mut_ptr()) } == 0;
    let rows = u16::from_ne_bytes([window[0], window[1]]) as usize;
    let columns = u16::from_ne_bytes([window[2], window[3]]) as usize;
    if ok && rows > 0 && columns > 0 { (columns, rows) } else { (100, 30) }
}
