use std::f64::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GestureDirection {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Default)]
pub struct GestureTracker {
    dx_acc: f64,
    dy_acc: f64,
}

impl GestureTracker {
    pub fn reset(&mut self) {
        self.dx_acc = 0.0;
        self.dy_acc = 0.0;
    }

    pub fn push_delta(&mut self, dx: i32, dy: i32) {
        self.dx_acc += f64::from(dx);
        self.dy_acc += f64::from(dy);
    }

    pub fn distance(&self) -> f64 {
        self.dx_acc.hypot(self.dy_acc)
    }

    pub fn vector(&self) -> (f64, f64) {
        (self.dx_acc, self.dy_acc)
    }

    /// Resolves a 4-way cardinal gesture once accumulated distance meets `threshold_px`.
    /// Screen coordinates: `+x` = Right, `-x` = Left, `-y` = Up, `+y` = Down.
    pub fn resolve_direction(&self, threshold_px: u32) -> Option<GestureDirection> {
        resolve_direction(self.dx_acc, self.dy_acc, threshold_px)
    }

    /// Resolves an Actions Ring slice index clockwise from 12 o'clock (top = `-y`),
    /// returning `None` inside `deadzone_px`.
    pub fn resolve_ring_slice(&self, deadzone_px: u32, slice_count: usize) -> Option<usize> {
        resolve_ring_slice(self.dx_acc, self.dy_acc, deadzone_px, slice_count)
    }
}

pub fn resolve_direction(dx: f64, dy: f64, threshold_px: u32) -> Option<GestureDirection> {
    if dx.hypot(dy) < f64::from(threshold_px) {
        return None;
    }

    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            Some(GestureDirection::Right)
        } else {
            Some(GestureDirection::Left)
        }
    } else if dy < 0.0 {
        Some(GestureDirection::Up)
    } else {
        Some(GestureDirection::Down)
    }
}

/// Maps pointer offset `(dx, dy)` to slice `0..slice_count` centered clockwise from 12 o'clock.
pub fn resolve_ring_slice(dx: f64, dy: f64, deadzone_px: u32, slice_count: usize) -> Option<usize> {
    if slice_count == 0 || dx.hypot(dy) < f64::from(deadzone_px) {
        return None;
    }

    let sector_angle = TAU / (slice_count as f64);
    // `dx.atan2(-dy)` yields 0 at 12 o'clock (0, -1), +PI/2 at 3 o'clock (1, 0),
    // +/-PI at 6 o'clock (0, 1), and -PI/2 at 9 o'clock (-1, 0).
    let raw_angle = dx.atan2(-dy);
    let shifted = (raw_angle + PI / (slice_count as f64)).rem_euclid(TAU);
    let idx = (shifted / sector_angle).floor() as usize;
    Some(idx % slice_count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_none_below_gesture_threshold_and_resolves_at_exact_boundary() {
        let mut tracker = GestureTracker::default();
        tracker.push_delta(20, 20); // dist ~28.28 < 40
        assert_eq!(tracker.resolve_direction(40), None);
        assert!((tracker.distance() - (20.0_f64.hypot(20.0))).abs() < 1e-9);
        assert_eq!(tracker.vector(), (20.0, 20.0));

        tracker.reset();
        assert_eq!(tracker.vector(), (0.0, 0.0));
        tracker.push_delta(40, 0);
        assert_eq!(tracker.resolve_direction(40), Some(GestureDirection::Right));
    }

    #[test]
    fn resolves_four_way_cardinal_and_diagonal_gestures() {
        assert_eq!(
            resolve_direction(0.0, -45.0, 40),
            Some(GestureDirection::Up)
        );
        assert_eq!(
            resolve_direction(10.0, -45.0, 40),
            Some(GestureDirection::Up)
        );
        assert_eq!(
            resolve_direction(0.0, 42.0, 40),
            Some(GestureDirection::Down)
        );
        assert_eq!(
            resolve_direction(-50.0, 12.0, 40),
            Some(GestureDirection::Left)
        );
        assert_eq!(
            resolve_direction(40.0, 0.0, 40),
            Some(GestureDirection::Right)
        );

        // Exact 45-degree diagonals tie-break deterministically to horizontal (`|dx| >= |dy|`).
        assert_eq!(
            resolve_direction(40.0, -40.0, 40),
            Some(GestureDirection::Right)
        );
        assert_eq!(
            resolve_direction(-40.0, 40.0, 40),
            Some(GestureDirection::Left)
        );
    }

    #[test]
    fn resolves_ring_slices_clockwise_from_top_with_deadzone() {
        assert_eq!(resolve_ring_slice(10.0, -10.0, 28, 4), None);
        assert_eq!(resolve_ring_slice(0.0, -27.9, 28, 4), None);
        assert_eq!(resolve_ring_slice(0.0, -28.0, 28, 4), Some(0));
        assert_eq!(resolve_ring_slice(50.0, 0.0, 28, 0), None);

        // 4 slices: 0=Top, 1=Right, 2=Bottom, 3=Left.
        assert_eq!(resolve_ring_slice(0.0, -50.0, 28, 4), Some(0));
        assert_eq!(resolve_ring_slice(50.0, 0.0, 28, 4), Some(1));
        assert_eq!(resolve_ring_slice(0.0, 50.0, 28, 4), Some(2));
        assert_eq!(resolve_ring_slice(-50.0, 0.0, 28, 4), Some(3));

        // 8 slices: 0=N, 1=NE, 2=E, 3=SE, 4=S, 5=SW, 6=W, 7=NW.
        assert_eq!(resolve_ring_slice(0.0, -60.0, 28, 8), Some(0));
        assert_eq!(resolve_ring_slice(50.0, -50.0, 28, 8), Some(1));
        assert_eq!(resolve_ring_slice(60.0, 0.0, 28, 8), Some(2));
        assert_eq!(resolve_ring_slice(50.0, 50.0, 28, 8), Some(3));
        assert_eq!(resolve_ring_slice(0.0, 60.0, 28, 8), Some(4));
        assert_eq!(resolve_ring_slice(-50.0, 50.0, 28, 8), Some(5));
        assert_eq!(resolve_ring_slice(-60.0, 0.0, 28, 8), Some(6));
        assert_eq!(resolve_ring_slice(-50.0, -50.0, 28, 8), Some(7));
    }

    #[test]
    fn covers_every_slice_for_five_six_and_seven_slice_rings() {
        for count in [4usize, 5, 6, 7, 8] {
            for idx in 0..count {
                let deg = (idx as f64) * (360.0 / (count as f64));
                let rad = deg.to_radians();
                let dx = 80.0 * rad.sin();
                let dy = -80.0 * rad.cos();
                assert_eq!(
                    resolve_ring_slice(dx, dy, 28, count),
                    Some(idx),
                    "count={count}, idx={idx}, deg={deg}"
                );
            }
        }
    }
}
