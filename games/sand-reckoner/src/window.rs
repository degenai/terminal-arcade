//! A window of our own on a Wayland desktop, with no library in between: this file speaks
//! the Wayland protocol over the desktop's socket. The picture is plain memory shared with
//! the desktop (wl_shm), and the keys arrive as press and release of physical keys.
//!
//! This is the only file that talks to Linux directly, so the only one with `unsafe`.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_void};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn memfd_create(name: *const c_char, flags: c_uint) -> c_int;
    fn ftruncate(fd: c_int, length: i64) -> c_int;
    fn mmap(address: *mut c_void, length: usize, protection: c_int, flags: c_int, fd: c_int, offset: i64) -> *mut c_void;
    fn munmap(address: *mut c_void, length: usize) -> c_int;
    fn sendmsg(fd: c_int, message: *const MessageHeader, flags: c_int) -> isize;
    fn close(fd: c_int) -> c_int;
}

#[repr(C)]
struct IoVec {
    base: *const c_void,
    length: usize,
}

#[repr(C)]
struct MessageHeader {
    name: *const c_void,
    name_length: u32,
    parts: *const IoVec,
    part_count: usize,
    control: *const c_void,
    control_length: usize,
    flags: c_int,
}

/// The note that carries one open file along with a message (SCM_RIGHTS).
#[repr(C)]
struct FileNote {
    length: usize,
    level: c_int,
    kind: c_int,
    fd: c_int,
    padding: c_int,
}

/// What the window tells the program.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    /// A physical key went down or up. The code is Linux's own number for the key.
    Key { code: u32, down: bool },
    /// The pointer is at this place in the window, in pixels.
    Pointer { x: f32, y: f32 },
    /// The pointer left the window, so no button is held any more.
    PointerGone,
    /// A button of the pointer went down or up: 272 is the left one, 273 the right one.
    Button { code: u32, down: bool },
    /// The window was closed, or the desktop went away.
    Closed,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Display,
    Registry,
    Listed,
    FrameShown,
    WindowManager,
    Frame,
    Toplevel,
    Seat,
    Keyboard,
    Pointer,
    Buffer(usize),
    Quiet,
}

/// Two pictures in one piece of shared memory: one on show, one to draw the next on.
struct Pictures {
    memory: *mut u8,
    bytes: usize,
    width: usize,
    height: usize,
    ids: [u32; 2],
    busy: [bool; 2],
}

pub struct Window {
    stream: UnixStream,
    /// Bytes read and not yet understood, and bytes to send.
    inbox: Vec<u8>,
    outbox: Vec<u8>,
    kinds: HashMap<u32, Kind>,
    spare: Vec<u32>,
    next: u32,
    compositor: u32,
    shm: u32,
    manager: u32,
    seat: u32,
    keyboard: u32,
    pointer: u32,
    surface: u32,
    frame: u32,
    toplevel: u32,
    /// The size the desktop asked for, until it is taken up.
    asked: (usize, usize),
    listed: bool,
    placed: bool,
    shown: bool,
    fullscreen: bool,
    pictures: Option<Pictures>,
    drawing: usize,
    /// In pixels.
    pub width: usize,
    pub height: usize,
    pub events: Vec<Event>,
    /// What went wrong, if the desktop reported an error.
    pub trouble: Option<String>,
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// A number as the desktop sends places: 24 bits of whole and 8 bits of fraction.
fn fixed(bits: u32) -> f32 {
    bits as i32 as f32 / 256.0
}

/// A message's arguments, built up piece by piece.
#[derive(Default)]
struct Arguments(Vec<u8>);

impl Arguments {
    fn number(mut self, value: u32) -> Arguments {
        self.0.extend(value.to_le_bytes());
        self
    }

    fn text(mut self, text: &str) -> Arguments {
        self.0.extend((text.len() as u32 + 1).to_le_bytes());
        self.0.extend(text.as_bytes());
        self.0.push(0);
        while self.0.len() % 4 != 0 {
            self.0.push(0);
        }
        self
    }
}

fn arguments() -> Arguments {
    Arguments::default()
}

impl Window {
    /// Opens a window. `name` is its title; `id` is how the desktop knows the program.
    pub fn open(name: &str, id: &str, fullscreen: bool) -> Result<Window, String> {
        let folder = std::env::var("XDG_RUNTIME_DIR").map_err(|_| "XDG_RUNTIME_DIR is not set")?;
        let display = std::env::var("WAYLAND_DISPLAY").map_err(|_| "this needs a Wayland desktop (WAYLAND_DISPLAY is not set)")?;
        let path = if display.starts_with('/') { display } else { format!("{folder}/{display}") };
        let stream = UnixStream::connect(&path).map_err(|e| format!("{path}: {e}"))?;
        let mut window = Window {
            stream,
            inbox: Vec::new(),
            outbox: Vec::new(),
            kinds: HashMap::from([(1, Kind::Display)]),
            spare: Vec::new(),
            next: 2,
            compositor: 0,
            shm: 0,
            manager: 0,
            seat: 0,
            keyboard: 0,
            pointer: 0,
            surface: 0,
            frame: 0,
            toplevel: 0,
            asked: (0, 0),
            listed: false,
            placed: false,
            shown: true,
            fullscreen,
            pictures: None,
            drawing: 0,
            width: 1280,
            height: 720,
            events: Vec::new(),
            trouble: None,
        };

        // Ask what the desktop offers, and wait for the whole list.
        let registry = window.new_id(Kind::Registry);
        window.send(1, 1, arguments().number(registry));
        let listed = window.new_id(Kind::Listed);
        window.send(1, 0, arguments().number(listed));
        window.wait_until(Duration::from_secs(3), |w| w.listed);
        if let Some(trouble) = window.trouble.take() {
            return Err(trouble);
        }
        if window.compositor == 0 || window.shm == 0 || window.manager == 0 {
            return Err("the desktop lacks wl_compositor, wl_shm or xdg_wm_base".to_owned());
        }

        // A surface, made a window of the ordinary kind.
        window.surface = window.new_id(Kind::Quiet);
        window.send(window.compositor, 0, arguments().number(window.surface));
        window.frame = window.new_id(Kind::Frame);
        window.send(window.manager, 2, arguments().number(window.frame).number(window.surface));
        window.toplevel = window.new_id(Kind::Toplevel);
        window.send(window.frame, 1, arguments().number(window.toplevel));
        window.send(window.toplevel, 2, arguments().text(name));
        window.send(window.toplevel, 3, arguments().text(id));
        if fullscreen {
            window.send(window.toplevel, 11, arguments().number(0));
        }
        // An empty commit asks the desktop where and how big the window is to be.
        window.send(window.surface, 6, arguments());
        window.wait_until(Duration::from_secs(3), |w| w.placed);
        match window.trouble.take() {
            Some(trouble) => Err(trouble),
            None if !window.placed => Err("the desktop did not place the window".to_owned()),
            None => Ok(window),
        }
    }

    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }

    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        self.fullscreen = fullscreen;
        if fullscreen {
            self.send(self.toplevel, 11, arguments().number(0));
        } else {
            self.send(self.toplevel, 12, arguments());
        }
    }

    /// The picture to draw the next frame on: `width` times `height` pixels, each 0x00RRGGBB,
    /// row by row from the top. Nothing if the desktop still holds both pictures.
    pub fn canvas(&mut self) -> Option<&mut [u32]> {
        let fits = self.pictures.as_ref().is_some_and(|p| (p.width, p.height) == (self.width, self.height));
        if !fits {
            self.make_pictures().ok()?;
        }
        let pictures = self.pictures.as_mut()?;
        self.drawing = (0..2).find(|i| !pictures.busy[*i])?;
        let pixels = pictures.width * pictures.height;
        // The memory is ours until `present` hands this picture to the desktop.
        Some(unsafe { std::slice::from_raw_parts_mut(pictures.memory.cast::<u32>().add(self.drawing * pixels), pixels) })
    }

    /// Shows what was drawn on the canvas, then waits until the desktop has put it on the
    /// screen, which paces the program to the monitor. Gives up waiting after a tenth of a second,
    /// as a hidden window is never shown.
    pub fn present(&mut self) {
        let Some(pictures) = self.pictures.as_mut() else { return };
        pictures.busy[self.drawing] = true;
        let (buffer, width, height) = (pictures.ids[self.drawing], pictures.width as u32, pictures.height as u32);
        self.send(self.surface, 1, arguments().number(buffer).number(0).number(0));
        self.send(self.surface, 9, arguments().number(0).number(0).number(width).number(height));
        let shown = self.new_id(Kind::FrameShown);
        self.send(self.surface, 3, arguments().number(shown));
        self.send(self.surface, 6, arguments());
        self.shown = false;
        self.wait_until(Duration::from_millis(100), |w| w.shown);
    }

    /// Listens to the desktop for a while without drawing.
    pub fn wait(&mut self, time: Duration) {
        self.wait_until(time, |_| false);
    }

    fn new_id(&mut self, kind: Kind) -> u32 {
        let id = self.spare.pop().unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        });
        self.kinds.insert(id, kind);
        id
    }

    fn send(&mut self, object: u32, request: u32, arguments: Arguments) {
        let size = 8 + arguments.0.len() as u32;
        self.outbox.extend(object.to_le_bytes());
        self.outbox.extend((size << 16 | request).to_le_bytes());
        self.outbox.extend(arguments.0);
    }

    fn flush(&mut self) {
        if !self.outbox.is_empty() && self.stream.write_all(&self.outbox).is_err() {
            self.lost("the desktop closed the connection");
        }
        self.outbox.clear();
    }

    fn lost(&mut self, why: &str) {
        if self.trouble.is_none() {
            self.trouble = Some(why.to_owned());
            self.events.push(Event::Closed);
        }
    }

    /// Sends what is waiting, then reads and acts on what the desktop says until `done` or
    /// until the time is up.
    fn wait_until(&mut self, time: Duration, done: impl Fn(&Window) -> bool) {
        let until = Instant::now() + time;
        let mut bytes = [0u8; 4096];
        loop {
            self.flush();
            let left = until.saturating_duration_since(Instant::now());
            if done(self) || self.trouble.is_some() || left.is_zero() {
                return;
            }
            let _ = self.stream.set_read_timeout(Some(left.max(Duration::from_millis(1))));
            // A file that comes with a message (the keyboard's layout) is dropped by a plain
            // read, which is what we want: keys are taken by where they are, not what they say.
            match self.stream.read(&mut bytes) {
                Ok(0) => self.lost("the desktop closed the connection"),
                Ok(count) => {
                    self.inbox.extend(&bytes[..count]);
                    self.understand();
                }
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(error) => self.lost(&error.to_string()),
            }
        }
    }

    /// Takes whole messages off the front of the inbox.
    fn understand(&mut self) {
        let mut at = 0;
        while self.inbox.len() - at >= 8 {
            let (object, head) = (word(&self.inbox, at), word(&self.inbox, at + 4));
            let size = (head >> 16) as usize;
            if size < 8 || self.inbox.len() - at < size {
                break;
            }
            let body = self.inbox[at + 8..at + size].to_vec();
            at += size;
            self.event(object, head & 0xffff, &body);
        }
        self.inbox.drain(..at);
    }

    fn event(&mut self, object: u32, event: u32, body: &[u8]) {
        let number = |at: usize| if body.len() >= at * 4 + 4 { word(body, at * 4) } else { 0 };
        match (self.kinds.get(&object).copied().unwrap_or(Kind::Quiet), event) {
            // An error: the object, a code, and words about it.
            (Kind::Display, 0) => {
                let length = (number(2) as usize).saturating_sub(1).min(body.len().saturating_sub(12));
                let words = String::from_utf8_lossy(&body[12..12 + length]).into_owned();
                self.lost(&format!("the desktop refused something: {words}"));
            }
            // An id of ours is free to use again.
            (Kind::Display, 1) => {
                if self.kinds.remove(&number(0)).is_some() {
                    self.spare.push(number(0));
                }
            }
            // One thing the desktop offers: its number, its name, its version.
            (Kind::Registry, 0) => {
                let length = (number(1) as usize).saturating_sub(1).min(body.len().saturating_sub(8));
                let interface = String::from_utf8_lossy(&body[8..8 + length]).into_owned();
                let version = number(2 + (number(1) as usize).div_ceil(4));
                let most = match interface.as_str() {
                    "wl_compositor" => 4,
                    "wl_shm" => 1,
                    "xdg_wm_base" => 2,
                    "wl_seat" => 5,
                    _ => return,
                };
                if most == 4 && version < 4 {
                    return self.lost("the desktop's wl_compositor is too old");
                }
                let kind = match interface.as_str() {
                    "xdg_wm_base" => Kind::WindowManager,
                    "wl_seat" => Kind::Seat,
                    _ => Kind::Quiet,
                };
                let id = self.new_id(kind);
                let version = version.min(most);
                self.send(object, 0, arguments().number(number(0)).text(&interface).number(version).number(id));
                match interface.as_str() {
                    "wl_compositor" => self.compositor = id,
                    "wl_shm" => self.shm = id,
                    "xdg_wm_base" => self.manager = id,
                    _ if self.seat == 0 => self.seat = id,
                    _ => {}
                }
            }
            (Kind::Listed, 0) => self.listed = true,
            (Kind::FrameShown, 0) => self.shown = true,
            // "Are you alive?"
            (Kind::WindowManager, 0) => self.send(object, 3, arguments().number(number(0))),
            // The desktop has decided about the window: agree, and take up the size it gave.
            (Kind::Frame, 0) => {
                self.send(object, 4, arguments().number(number(0)));
                if self.asked.0 > 0 && self.asked.1 > 0 {
                    (self.width, self.height) = self.asked;
                }
                self.placed = true;
            }
            (Kind::Toplevel, 0) => self.asked = (number(0) as usize, number(1) as usize),
            (Kind::Toplevel, 1) => self.events.push(Event::Closed),
            // What the seat has: bit 0 is a pointer, bit 1 a keyboard.
            (Kind::Seat, 0) => {
                if number(0) & 2 != 0 && self.keyboard == 0 {
                    self.keyboard = self.new_id(Kind::Keyboard);
                    self.send(object, 1, arguments().number(self.keyboard));
                }
                if number(0) & 1 != 0 && self.pointer == 0 {
                    self.pointer = self.new_id(Kind::Pointer);
                    self.send(object, 0, arguments().number(self.pointer));
                }
            }
            // The pointer came in: serial, surface, x, y. It gets no picture of the desktop's
            // (no surface, at no offset), as the program draws its own mark.
            (Kind::Pointer, 0) => {
                self.send(object, 0, arguments().number(number(0)).number(0).number(0).number(0));
                self.events.push(Event::Pointer { x: fixed(number(2)), y: fixed(number(3)) });
            }
            (Kind::Pointer, 1) => self.events.push(Event::PointerGone),
            // It moved: time, x, y.
            (Kind::Pointer, 2) => self.events.push(Event::Pointer { x: fixed(number(1)), y: fixed(number(2)) }),
            // A button: serial, time, code, and 1 for down or 0 for up.
            (Kind::Pointer, 3) => self.events.push(Event::Button { code: number(2), down: number(3) == 1 }),
            // A key: serial, time, code, and 1 for down or 0 for up. Repeats are left out.
            (Kind::Keyboard, 3) if number(3) < 2 => self.events.push(Event::Key { code: number(2), down: number(3) == 1 }),
            // The desktop is done with a picture, so it can be drawn on again.
            (Kind::Buffer(which), 0) => {
                if let Some(pictures) = self.pictures.as_mut().filter(|p| p.ids[which] == object) {
                    pictures.busy[which] = false;
                }
            }
            _ => {}
        }
    }

    /// Shared memory for two pictures of the window's size, in place of the old ones.
    fn make_pictures(&mut self) -> Result<(), ()> {
        self.drop_pictures();
        let (width, height) = (self.width, self.height);
        let bytes = width * height * 4 * 2;
        // Memory with no file behind it, shared by handing the desktop its descriptor.
        let fd = unsafe { memfd_create(c"sand-reckoner".as_ptr(), 0) };
        if fd < 0 || unsafe { ftruncate(fd, bytes as i64) } != 0 {
            self.lost("no shared memory for the picture");
            return Err(());
        }
        // Readable and writable (3), shared (1).
        let memory = unsafe { mmap(std::ptr::null_mut(), bytes, 3, 1, fd, 0) };
        if memory as isize == -1 {
            unsafe { close(fd) };
            self.lost("no shared memory for the picture");
            return Err(());
        }

        // The message that makes the pool goes alone, with the descriptor riding along.
        self.flush();
        let pool = self.new_id(Kind::Quiet);
        self.send(self.shm, 0, arguments().number(pool).number(bytes as u32));
        let message = std::mem::take(&mut self.outbox);
        let part = IoVec { base: message.as_ptr().cast(), length: message.len() };
        // Level 1 is the socket itself, kind 1 is "these are open files".
        let note = FileNote { length: 20, level: 1, kind: 1, fd, padding: 0 };
        let header = MessageHeader {
            name: std::ptr::null(),
            name_length: 0,
            parts: &part,
            part_count: 1,
            control: (&raw const note).cast(),
            control_length: std::mem::size_of::<FileNote>(),
            flags: 0,
        };
        let sent = unsafe { sendmsg(self.stream.as_raw_fd(), &header, 0) };
        unsafe { close(fd) };
        if sent != message.len() as isize {
            unsafe { munmap(memory, bytes) };
            self.lost("could not hand the picture's memory to the desktop");
            return Err(());
        }

        let mut ids = [0; 2];
        for (which, id) in ids.iter_mut().enumerate() {
            *id = self.new_id(Kind::Buffer(which));
            let offset = (which * width * height * 4) as u32;
            // Format 1 is XRGB8888: a pixel is 0x00RRGGBB.
            self.send(pool, 0, arguments().number(*id).number(offset).number(width as u32).number(height as u32).number(width as u32 * 4).number(1));
        }
        // The pictures keep the pool alive.
        self.send(pool, 1, arguments());
        self.pictures = Some(Pictures { memory: memory.cast(), bytes, width, height, ids, busy: [false; 2] });
        Ok(())
    }

    fn drop_pictures(&mut self) {
        if let Some(pictures) = self.pictures.take() {
            for id in pictures.ids {
                self.send(id, 0, arguments());
                // Its release may still be on the way: let it fall on deaf ears.
                self.kinds.insert(id, Kind::Quiet);
            }
            unsafe { munmap(pictures.memory.cast(), pictures.bytes) };
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.drop_pictures();
        self.flush();
    }
}
