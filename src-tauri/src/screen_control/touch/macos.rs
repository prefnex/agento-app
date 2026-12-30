//! macOS gives a listener every event, with the process that made it. The permission the
//! mouse needs (Accessibility) is enough.

use super::{Act, Key};
use std::{ffi::c_void, process, ptr, sync::mpsc, thread};

type Ref = *mut c_void;
type OnEvent = extern "C" fn(Ref, u32, Ref, Ref) -> Ref;

const SESSION: u32 = 1;
const FIRST: u32 = 0;
const LISTEN_ONLY: u32 = 1;

const LEFT_DOWN: u32 = 1;
const RIGHT_DOWN: u32 = 3;
const MOVED: u32 = 5;
const LEFT_DRAGGED: u32 = 6;
const RIGHT_DRAGGED: u32 = 7;
const KEY_DOWN: u32 = 10;
const FLAGS_CHANGED: u32 = 12;
const SCROLLED: u32 = 22;
const OTHER_DOWN: u32 = 25;
const OTHER_DRAGGED: u32 = 27;
const TURNED_OFF_BY_TIME: u32 = 0xFFFF_FFFE;
const TURNED_OFF_BY_INPUT: u32 = 0xFFFF_FFFF;
const WANTED: [u32; 10] = [
    LEFT_DOWN,
    RIGHT_DOWN,
    MOVED,
    LEFT_DRAGGED,
    RIGHT_DRAGGED,
    KEY_DOWN,
    FLAGS_CHANGED,
    SCROLLED,
    OTHER_DOWN,
    OTHER_DRAGGED,
];

const DELTA_X: u32 = 4;
const DELTA_Y: u32 = 5;
const KEY_CODE: u32 = 9;
const MADE_BY: u32 = 41;
const X_KEY: i64 = 7;
const CONTROL: u64 = 0x4_0000;
const OPTION: u64 = 0x8_0000;

/// How often the thread asks whether the session goes on, in seconds.
const CHECK: f64 = 0.1;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events: u64,
        on_event: OnEvent,
        ours: Ref,
    ) -> Ref;
    fn CGEventTapEnable(tap: Ref, enable: bool);
    fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
    fn CGEventGetFlags(event: Ref) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopDefaultMode: Ref;
    fn CFMachPortCreateRunLoopSource(allocator: Ref, port: Ref, order: isize) -> Ref;
    fn CFMachPortInvalidate(port: Ref);
    fn CFRunLoopGetCurrent() -> Ref;
    fn CFRunLoopAddSource(run_loop: Ref, source: Ref, mode: Ref);
    fn CFRunLoopRunInMode(mode: Ref, seconds: f64, return_after_one: u8) -> i32;
    fn CFRelease(object: Ref);
}

struct Listener {
    tap: Ref,
    tell: Box<dyn Fn(Act)>,
}

extern "C" fn on_event(_: Ref, kind: u32, event: Ref, ours: Ref) -> Ref {
    // SAFETY: `watch` gives its own listener, which outlives the tap.
    let listener = unsafe { &*ours.cast::<Listener>() };
    if kind == TURNED_OFF_BY_TIME || kind == TURNED_OFF_BY_INPUT {
        // SAFETY: the tap of this listener.
        unsafe { CGEventTapEnable(listener.tap, true) };
        return event;
    }
    // SAFETY: a valid event, for the length of this call.
    let field = |field| unsafe { CGEventGetIntegerValueField(event, field) };
    if field(MADE_BY) == i64::from(process::id()) {
        return event;
    }
    let tell = &listener.tell;
    match kind {
        MOVED | LEFT_DRAGGED | RIGHT_DRAGGED | OTHER_DRAGGED => {
            let distance = field(DELTA_X).abs() + field(DELTA_Y).abs();
            tell(Act::Moved(distance as f64));
        }
        KEY_DOWN | FLAGS_CHANGED => {
            // SAFETY: as above.
            let flags = unsafe { CGEventGetFlags(event) };
            tell(Act::Key(Key::Ctrl, flags & CONTROL != 0));
            tell(Act::Key(Key::Alt, flags & OPTION != 0));
            if kind == KEY_DOWN {
                let is_x = field(KEY_CODE) == X_KEY;
                tell(Act::Key(if is_x { Key::X } else { Key::Other }, true));
            }
        }
        _ => tell(Act::Pressed),
    }
    event
}

pub fn watch(
    goes_on: impl Fn() -> bool + Send + 'static,
    tell: impl Fn(Act) + Send + 'static,
) -> Result<(), String> {
    let (ready, is_ready) = mpsc::channel();
    thread::spawn(move || {
        let ours = Box::into_raw(Box::new(Listener {
            tap: ptr::null_mut(),
            tell: Box::new(tell),
        }));
        let events = WANTED.iter().fold(0, |mask, kind| mask | 1_u64 << kind);
        // SAFETY: `ours` is freed below, after the tap is gone. What is created here is
        // released here, on the same thread.
        unsafe {
            let tap = CGEventTapCreate(SESSION, FIRST, LISTEN_ONLY, events, on_event, ours.cast());
            if tap.is_null() {
                drop(Box::from_raw(ours));
                let _ = ready.send(Err("macOS allows no listener".to_owned()));
                return;
            }
            (*ours).tap = tap;
            let source = CFMachPortCreateRunLoopSource(ptr::null_mut(), tap, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopDefaultMode);
            CGEventTapEnable(tap, true);
            let _ = ready.send(Ok(()));
            while goes_on() {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, CHECK, 0);
            }
            CGEventTapEnable(tap, false);
            CFMachPortInvalidate(tap);
            CFRelease(source);
            CFRelease(tap);
            drop(Box::from_raw(ours));
        }
    });
    is_ready.recv().map_err(|error| error.to_string())?
}
