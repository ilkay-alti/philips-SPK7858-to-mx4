/// Display geometry for a single monitor in a desktop coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: u32,
    pub work_height: u32,
    pub scale_factor: f64,
}

impl MonitorGeometry {
    pub fn contains_point(&self, px: i32, py: i32) -> bool {
        let right = self.x.saturating_add(self.width as i32);
        let bottom = self.y.saturating_add(self.height as i32);
        px >= self.x && px < right && py >= self.y && py < bottom
    }

    fn distance_sq_to_point(&self, px: i32, py: i32) -> i64 {
        let right = self.x.saturating_add((self.width as i32).saturating_sub(1));
        let bottom = self
            .y
            .saturating_add((self.height as i32).saturating_sub(1));
        let clamped_x = px.clamp(self.x, right.max(self.x));
        let clamped_y = py.clamp(self.y, bottom.max(self.y));
        let dx = i64::from(px) - i64::from(clamped_x);
        let dy = i64::from(py) - i64::from(clamped_y);
        dx * dx + dy * dy
    }
}

/// Computed top-left window coordinates and physical pixel size for the Actions Ring window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingPlacement {
    pub x: i32,
    pub y: i32,
    pub size_px: u32,
    pub scale_factor: f64,
    pub clamped: bool,
}

/// Computes exact physical-pixel placement for a square logical-size overlay (`logical_size` CSS px)
/// centered on `(cursor_x, cursor_y)`, scaling properly for HiDPI / fractional DPI and clamping
/// strictly inside the active monitor's `work_area` so it never clips behind taskbars/docks or
/// splits across monitor seams.
pub fn compute_ring_placement(
    cursor_x: i32,
    cursor_y: i32,
    logical_size: u32,
    monitors: &[MonitorGeometry],
) -> Option<RingPlacement> {
    if monitors.is_empty() || logical_size == 0 {
        return None;
    }

    let mon = monitors
        .iter()
        .find(|m| m.contains_point(cursor_x, cursor_y))
        .or_else(|| {
            monitors
                .iter()
                .min_by_key(|m| m.distance_sq_to_point(cursor_x, cursor_y))
        })?;

    let scale = if mon.scale_factor.is_finite() && mon.scale_factor > 0.0 {
        mon.scale_factor
    } else {
        1.0
    };
    let size_px = ((logical_size as f64) * scale).round().max(1.0) as u32;
    let half_px = (size_px / 2) as i32;

    let work_w = if mon.work_width > 0 {
        mon.work_width
    } else {
        mon.width
    };
    let work_h = if mon.work_height > 0 {
        mon.work_height
    } else {
        mon.height
    };

    let ideal_x = cursor_x.saturating_sub(half_px);
    let ideal_y = cursor_y.saturating_sub(half_px);

    let max_x = mon
        .work_x
        .saturating_add((work_w as i32).saturating_sub(size_px as i32))
        .max(mon.work_x);
    let max_y = mon
        .work_y
        .saturating_add((work_h as i32).saturating_sub(size_px as i32))
        .max(mon.work_y);

    let x = ideal_x.clamp(mon.work_x, max_x);
    let y = ideal_y.clamp(mon.work_y, max_y);

    Some(RingPlacement {
        x,
        y,
        size_px,
        scale_factor: scale,
        clamped: x != ideal_x || y != ideal_y,
    })
}

/// Computes exact logical-coordinate top-left placement clamped inside a single monitor's logical
/// `work_area` (used by compositors like GNOME Mutter whose pointer/window APIs operate in
/// logical coordinates).
pub fn compute_logical_ring_placement(
    cursor_x: i32,
    cursor_y: i32,
    logical_size: u32,
    work_x: i32,
    work_y: i32,
    work_width: u32,
    work_height: u32,
) -> (i32, i32) {
    let half = (logical_size / 2) as i32;
    let ideal_x = cursor_x.saturating_sub(half);
    let ideal_y = cursor_y.saturating_sub(half);
    let max_x = work_x
        .saturating_add((work_width as i32).saturating_sub(logical_size as i32))
        .max(work_x);
    let max_y = work_y
        .saturating_add((work_height as i32).saturating_sub(logical_size as i32))
        .max(work_y);
    (ideal_x.clamp(work_x, max_x), ideal_y.clamp(work_y, max_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(
        bounds: (i32, i32, u32, u32),
        work: (i32, i32, u32, u32),
        scale: f64,
    ) -> MonitorGeometry {
        MonitorGeometry {
            x: bounds.0,
            y: bounds.1,
            width: bounds.2,
            height: bounds.3,
            work_x: work.0,
            work_y: work.1,
            work_width: work.2,
            work_height: work.3,
            scale_factor: scale,
        }
    }

    #[test]
    fn centers_with_true_hidpi_scale_factor_on_4k_and_fractional_displays() {
        let displays = [
            // Primary 4K at 200% scaling with 96px bottom taskbar.
            mon((0, 0, 3840, 2160), (0, 0, 3840, 2064), 2.0),
            // Secondary 1440p at 125% fractional scaling on the right.
            mon((3840, 0, 2560, 1440), (3840, 0, 2560, 1392), 1.25),
        ];

        // At 200% scale, logical 360px window is 720px physical (half = 360px).
        let p1 = compute_ring_placement(1500, 1000, 360, &displays).unwrap();
        assert_eq!(p1.size_px, 720);
        assert_eq!((p1.x, p1.y), (1140, 640));
        assert!(!p1.clamped);

        // At 125% scale, logical 360px window is 450px physical (half = 225px).
        let p2 = compute_ring_placement(4800, 700, 360, &displays).unwrap();
        assert_eq!(p2.size_px, 450);
        assert_eq!((p2.x, p2.y), (4575, 475));
        assert!(!p2.clamped);
    }

    #[test]
    fn handles_triple_monitor_negative_coords_and_never_splits_across_seam() {
        let displays = [
            // Left monitor in negative X space (Ubuntu left dock 64px, top bar 32px).
            mon((-1920, 0, 1920, 1080), (-1856, 32, 1856, 1048), 1.0),
            // Center primary 1080p (GNOME top bar 32px).
            mon((0, 0, 1920, 1080), (0, 32, 1920, 1048), 1.0),
            // Right secondary 1440x900 (no top bar).
            mon((1920, 0, 1440, 900), (1920, 0, 1440, 900), 1.0),
        ];

        // Cursor 30px from seam on center monitor -> clamped inside center monitor (no split).
        let seam = compute_ring_placement(1890, 500, 360, &displays).unwrap();
        assert_eq!((seam.x, seam.y), (1560, 320));
        assert!(seam.clamped);

        // Cursor near top-left dock on negative-X left monitor -> respects dock & top bar.
        let left_edge = compute_ring_placement(-1880, 20, 360, &displays).unwrap();
        assert_eq!((left_edge.x, left_edge.y), (-1856, 32));
        assert!(left_edge.clamped);

        // Cursor on right 1440x900 monitor near bottom-right corner.
        let right_corner = compute_ring_placement(3340, 880, 360, &displays).unwrap();
        assert_eq!((right_corner.x, right_corner.y), (3000, 540));
        assert!(right_corner.clamped);
    }

    #[test]
    fn nearest_monitor_fallback_handles_out_of_bounds_cursor_and_logical_clamping() {
        let displays = [mon((0, 0, 1920, 1080), (0, 32, 1920, 1048), 1.0)];
        assert!(compute_ring_placement(500, 500, 360, &[]).is_none());

        let edge = compute_ring_placement(1925, 1085, 360, &displays).unwrap();
        assert_eq!((edge.x, edge.y), (1560, 720));
        assert!(edge.clamped);

        assert_eq!(
            compute_logical_ring_placement(2000, 40, 360, 1920, 0, 1440, 900),
            (1920, 0)
        );
        assert_eq!(
            compute_logical_ring_placement(2600, 450, 360, 1920, 0, 1440, 900),
            (2420, 270)
        );
    }
}
