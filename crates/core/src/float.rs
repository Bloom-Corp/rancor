//! A small live picture of a window that floats in a corner of the screen: how large it is and where it comes to rest.
use crate::{rect, Rect};

/// How wide it can be, in units; and never more than this part of the screen.
pub const WIDE: (f32, f32) = (180.0, 900.0);
const MOST: f32 = 0.62;

/// As large as wanted, in the shape of the window, and so that there is still something of the screen left.
pub fn size(shape: (f32, f32), wide: f32, area: Rect, k: f32) -> (f32, f32) {
    let (w, h) = (shape.0.max(1.0), shape.1.max(1.0));
    let most = (area.w * MOST).min(area.h * MOST * w / h);
    // Something tall and narrow would get far too high: what counts is the longer side.
    let wide = if h > w { wide * w / h } else { wide };
    let w2 = (wide * k).min(most).round();
    (w2, (w2 * h / w).round())
}
/// Upper left, upper right, lower left, lower right.
pub fn home(corner: u8, size: (f32, f32), area: Rect, gap: f32) -> Rect {
    let x = if corner & 1 == 0 { area.x + gap } else { area.right() - gap - size.0 };
    let y = if corner & 2 == 0 { area.y + gap } else { area.bottom() - gap - size.1 };
    rect(x, y, size.0, size.1)
}
/// The corner for something let go here, when it moves that fast, in pixels a second: it goes where it was thrown.
pub fn corner(r: Rect, speed: (f32, f32), area: Rect) -> u8 {
    let (x, y) = (r.cx() + speed.0 * 0.18, r.cy() + speed.1 * 0.18);
    (x > area.cx()) as u8 | ((y > area.cy()) as u8) << 1
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Rect = Rect { x: 0.0, y: 30.0, w: 1920.0, h: 1000.0 };
    #[test]
    fn it_keeps_its_shape_and_leaves_room() {
        assert_eq!(size((1600.0, 900.0), 320.0, A, 1.5), (480.0, 270.0));
        let (w, h) = size((1600.0, 900.0), 5000.0, A, 1.0);
        assert!(h <= 621.0 && (w / h - 16.0 / 9.0).abs() < 0.01);
        // As high as another one would be wide.
        assert_eq!(size((500.0, 1000.0), 320.0, A, 1.0), (160.0, 320.0));
    }
    #[test]
    fn it_rests_in_a_corner() {
        assert_eq!(home(0, (300.0, 200.0), A, 16.0), rect(16.0, 46.0, 300.0, 200.0));
        assert_eq!(home(3, (300.0, 200.0), A, 16.0), rect(1604.0, 814.0, 300.0, 200.0));
        let r = rect(600.0, 300.0, 300.0, 200.0);
        assert_eq!(corner(r, (0.0, 0.0), A), 0);
        assert_eq!(corner(r, (3000.0, 0.0), A), 1);
        assert_eq!(corner(r, (3000.0, 2500.0), A), 3);
    }
}
