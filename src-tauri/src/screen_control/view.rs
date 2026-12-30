//! The pictures the assistant sees, and where a point in one is on the desktop (DC-42).

use serde::{Deserialize, Serialize};

/// Large enough to read, small enough for a model to place a point exactly.
const LONGEST_SIDE: f64 = 1280.0;

/// One screen, in the units the mouse moves in: pixels, or points on macOS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// From 1, the main screen first.
    pub number: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A picture of a whole screen, as the model saw it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct View {
    pub screen: u32,
    pub width: u32,
    pub height: u32,
}

/// The size a picture is sent in. Never enlarged.
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    let scale = (LONGEST_SIDE / f64::from(width.max(height).max(1))).min(1.0);
    let scaled = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (scaled(width), scaled(height))
}

impl Screen {
    pub fn view(&self) -> View {
        let (width, height) = fit(self.width, self.height);
        View {
            screen: self.number,
            width,
            height,
        }
    }

    /// The middle of a pixel of the view, on the desktop. None outside the view.
    pub fn point(&self, x: u32, y: u32) -> Option<(i32, i32)> {
        let view = self.view();
        if x >= view.width || y >= view.height {
            return None;
        }
        let along = |at: u32, seen: u32, real: u32| {
            ((f64::from(at) + 0.5) * f64::from(real) / f64::from(seen)) as i32
        };
        Some((
            self.x + along(x, view.width, self.width),
            self.y + along(y, view.height, self.height),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_lands_on_a_scaled_and_on_a_second_screen() {
        let main = Screen {
            number: 1,
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
        };
        assert_eq!((main.view().width, main.view().height), (1280, 720));
        assert_eq!(main.point(0, 0), Some((1, 1)));
        assert_eq!(main.point(1279, 719), Some((2559, 1439)));
        assert_eq!(main.point(1280, 0), None);

        let left = Screen {
            number: 2,
            x: -1080,
            y: 200,
            width: 1080,
            height: 1920,
        };
        assert_eq!((left.view().width, left.view().height), (720, 1280));
        assert_eq!(left.point(360, 640), Some((-540, 1160)));

        let small = Screen {
            number: 1,
            x: 0,
            y: 0,
            width: 800,
            height: 600,
        };
        assert_eq!(small.point(799, 10), Some((799, 10)));
    }
}
