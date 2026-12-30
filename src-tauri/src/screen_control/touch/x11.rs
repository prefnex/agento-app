//! X11 gives every device's input to who asks, with the device it came from. What a
//! program makes comes from the devices named XTEST.

use super::{Act, Key};
use std::{sync::mpsc, thread, time::Duration};
use x11rb::{
    connection::Connection,
    protocol::{
        xinput::{ConnectionExt as _, Device, EventMask, Fp3232, XIEventMask},
        Event,
    },
    rust_connection::RustConnection,
};

type Failure = Box<dyn std::error::Error>;

const PAUSE: Duration = Duration::from_millis(8);
/// XInput says how far each axis moved. The first two are the mouse, the others its wheel.
const MOUSE_AXES: u32 = 0b11;

fn listen() -> Result<(RustConnection, Vec<u16>), Failure> {
    let (connection, screen) = x11rb::connect(None)?;
    // From this version on, raw events name their device.
    connection.xinput_xi_query_version(2, 2)?.reply()?;
    let programs = connection
        .xinput_xi_query_device(u16::from(bool::from(Device::ALL)))?
        .reply()?
        .infos
        .into_iter()
        .filter(|device| String::from_utf8_lossy(&device.name).contains("XTEST"))
        .map(|device| device.deviceid)
        .collect::<Vec<_>>();
    if programs.is_empty() {
        return Err("no XTEST device to tell apart".into());
    }
    let mask = XIEventMask::RAW_MOTION
        | XIEventMask::RAW_BUTTON_PRESS
        | XIEventMask::RAW_KEY_PRESS
        | XIEventMask::RAW_KEY_RELEASE
        | XIEventMask::RAW_TOUCH_BEGIN;
    connection
        .xinput_xi_select_events(
            connection.setup().roots[screen].root,
            &[EventMask {
                deviceid: u16::from(bool::from(Device::ALL_MASTER)),
                mask: vec![mask],
            }],
        )?
        .check()?;
    Ok((connection, programs))
}

/// The same places on every keyboard, whatever layout is on.
fn key(code: u32) -> Key {
    match code {
        37 | 105 => Key::Ctrl,
        64 => Key::Alt,
        53 => Key::X,
        _ => Key::Other,
    }
}

fn distance(mask: &[u32], values: &[Fp3232]) -> f64 {
    let axes = mask.first().copied().unwrap_or(0) & MOUSE_AXES;
    values
        .iter()
        .take(axes.count_ones() as usize)
        .map(|value| (f64::from(value.integral) + f64::from(value.frac) / 2_f64.powi(32)).abs())
        .sum()
}

pub fn watch(
    goes_on: impl Fn() -> bool + Send + 'static,
    tell: impl Fn(Act) + Send + 'static,
) -> Result<(), String> {
    let (ready, is_ready) = mpsc::channel();
    thread::spawn(move || {
        let (connection, programs) = match listen() {
            Ok(listening) => listening,
            Err(error) => {
                let _ = ready.send(Err(error.to_string()));
                return;
            }
        };
        let _ = ready.send(Ok(()));
        while goes_on() {
            let event = match connection.poll_for_event() {
                Ok(Some(event)) => event,
                Ok(None) => {
                    thread::sleep(PAUSE);
                    continue;
                }
                Err(_) => return,
            };
            let (source, act) = match event {
                Event::XinputRawMotion(event) => (
                    event.sourceid,
                    Act::Moved(distance(&event.valuator_mask, &event.axisvalues_raw)),
                ),
                Event::XinputRawButtonPress(event) => (event.sourceid, Act::Pressed),
                Event::XinputRawTouchBegin(event) => (event.sourceid, Act::Pressed),
                Event::XinputRawKeyPress(event) => {
                    (event.sourceid, Act::Key(key(event.detail), true))
                }
                Event::XinputRawKeyRelease(event) => {
                    (event.sourceid, Act::Key(key(event.detail), false))
                }
                _ => continue,
            };
            if !programs.contains(&source) {
                tell(act);
            }
        }
    });
    is_ready.recv().map_err(|error| error.to_string())?
}
