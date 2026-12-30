//! Windows tells a hook about all input, and marks what a program made.

use super::{Act, Key};
use std::{cell::RefCell, sync::mpsc, thread, time::Duration};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW,
        SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
        LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, PM_REMOVE, QS_ALLINPUT, WH_KEYBOARD_LL, WH_MOUSE_LL,
        WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN,
    },
};

/// How often the thread asks whether the session goes on.
const CHECK: Duration = Duration::from_millis(100);

struct Listener {
    tell: Box<dyn Fn(Act)>,
    /// A hook is told where the mouse goes, not how far.
    last: Option<POINT>,
}

thread_local! {
    // Windows calls a hook on the thread that set it, and gives it nothing of ours.
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

fn tell(act: Act) {
    LISTENER.with_borrow(|listener| {
        if let Some(listener) = listener {
            (listener.tell)(act);
        }
    });
}

unsafe extern "system" fn on_mouse(code: i32, kind: WPARAM, about: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: Windows gives a valid pointer to this for a mouse hook.
        let event = unsafe { &*(about.0 as *const MSLLHOOKSTRUCT) };
        let is_program = event.flags & LLMHF_INJECTED != 0;
        match kind.0 as u32 {
            WM_MOUSEMOVE => {
                let distance = LISTENER.with_borrow_mut(|listener| {
                    let last = listener.as_mut()?.last.replace(event.pt);
                    let from = last?;
                    Some(f64::from(
                        (event.pt.x - from.x).abs() + (event.pt.y - from.y).abs(),
                    ))
                });
                if !is_program {
                    tell(Act::Moved(distance.unwrap_or(0.0)));
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
                if !is_program =>
            {
                tell(Act::Pressed);
            }
            _ => {}
        }
    }
    // SAFETY: what Windows gave, passed on.
    unsafe { CallNextHookEx(None, code, kind, about) }
}

unsafe extern "system" fn on_key(code: i32, kind: WPARAM, about: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: Windows gives a valid pointer to this for a keyboard hook.
        let event = unsafe { &*(about.0 as *const KBDLLHOOKSTRUCT) };
        if !event.flags.contains(LLKHF_INJECTED) {
            let key = match event.vkCode {
                0xA2 | 0xA3 => Key::Ctrl,
                0xA4 => Key::Alt,
                0x58 => Key::X,
                _ => Key::Other,
            };
            let is_down = matches!(kind.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            tell(Act::Key(key, is_down));
        }
    }
    // SAFETY: what Windows gave, passed on.
    unsafe { CallNextHookEx(None, code, kind, about) }
}

struct Hooks([HHOOK; 2]);

impl Hooks {
    fn set() -> windows::core::Result<Self> {
        // SAFETY: both functions live as long as the program.
        unsafe {
            let program = GetModuleHandleW(None)?;
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(program.into()), 0)?;
            match SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(program.into()), 0) {
                Ok(keys) => Ok(Self([mouse, keys])),
                Err(error) => {
                    let _ = UnhookWindowsHookEx(mouse);
                    Err(error)
                }
            }
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in self.0 {
            // SAFETY: set by this thread, and removed once.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
    }
}

pub fn watch(
    goes_on: impl Fn() -> bool + Send + 'static,
    tell: impl Fn(Act) + Send + 'static,
) -> Result<(), String> {
    let (ready, is_ready) = mpsc::channel();
    thread::spawn(move || {
        LISTENER.set(Some(Listener {
            tell: Box::new(tell),
            last: None,
        }));
        let _hooks = match Hooks::set() {
            Ok(hooks) => hooks,
            Err(error) => {
                let _ = ready.send(Err(error.to_string()));
                return;
            }
        };
        let _ = ready.send(Ok(()));
        // Windows calls the hooks while this thread waits for messages.
        while goes_on() {
            // SAFETY: `message` is ours, and written before it is read.
            unsafe {
                MsgWaitForMultipleObjects(None, false, CHECK.as_millis() as u32, QS_ALLINPUT);
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
        }
    });
    is_ready.recv().map_err(|error| error.to_string())?
}
