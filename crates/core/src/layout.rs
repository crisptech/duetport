//! Rectangles for the views, from the window's client size and scale.
//!
//! The frame view fills the window and draws the sidebar (left) and the player dock (bottom).
//! Service views sit above it, over the content area that is left.

/// Logical (96-dpi) pixels.
pub const SIDEBAR_W: f64 = 72.0;
/// The player dock's zone, margins included (frame.css `--bar`).
pub const BAR_H: f64 = 108.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub frame: Rect,
    pub content: Rect,
}

fn px(logical: f64, scale: f64) -> u32 {
    (logical * scale).round().max(0.0) as u32
}

/// `width`/`height` are the client size in physical pixels.
pub fn main_layout(width: u32, height: u32, scale: f64) -> Layout {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let side = px(SIDEBAR_W, scale).min(width);
    let bar = px(BAR_H, scale).min(height);
    Layout {
        frame: Rect { x: 0, y: 0, w: width, h: height },
        content: Rect { x: side as i32, y: 0, w: width - side, h: height - bar },
    }
}

/// The queue panel's width (frame.css `--queue-w`).
pub const QUEUE_W: f64 = 340.0;
/// From this window width (logical) the queue panel sits beside the service page; narrower
/// windows have it cover the page.
pub const QUEUE_BESIDE_MIN_W: f64 = 900.0;

/// The queue panel fits beside the service page in a window `width` physical pixels wide.
pub fn queue_beside(width: u32, scale: f64) -> bool {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    width as f64 / scale >= QUEUE_BESIDE_MIN_W
}

/// `l` with the queue panel open beside the page: the page gives up the panel's width.
pub fn with_queue(mut l: Layout, scale: f64) -> Layout {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    l.content.w -= px(QUEUE_W, scale).min(l.content.w);
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_leaves_room_for_sidebar_and_bar() {
        let l = main_layout(1280, 800, 1.0);
        assert_eq!(l.frame, Rect { x: 0, y: 0, w: 1280, h: 800 });
        assert_eq!(l.content, Rect { x: 72, y: 0, w: 1208, h: 692 });
    }

    #[test]
    fn scales_with_dpi() {
        let l = main_layout(1920, 1200, 1.5);
        assert_eq!(l.content, Rect { x: 108, y: 0, w: 1812, h: 1038 });
        let l = main_layout(2000, 1000, 1.25);
        assert_eq!(l.content, Rect { x: 90, y: 0, w: 1910, h: 865 });
    }

    #[test]
    fn bar_height_matches_the_frame_stylesheet() {
        let css = include_str!("../../../assets/frame/frame.css");
        assert!(css.contains(&format!("--bar: {}px;", BAR_H)), "frame.css --bar differs from BAR_H");
        assert!(css.contains(&format!("--side: {}px;", SIDEBAR_W)), "frame.css --side differs from SIDEBAR_W");
    }

    #[test]
    fn tiny_and_minimised_windows_do_not_underflow() {
        assert_eq!(main_layout(0, 0, 1.0).content, Rect { x: 0, y: 0, w: 0, h: 0 });
        let l = main_layout(50, 40, 2.0);
        assert_eq!(l.content.w, 0);
        assert_eq!(l.content.h, 0);
    }

    #[test]
    fn bad_scale_falls_back_to_one() {
        assert_eq!(main_layout(800, 600, f64::NAN), main_layout(800, 600, 1.0));
        assert_eq!(main_layout(800, 600, 0.0), main_layout(800, 600, 1.0));
    }

    #[test]
    fn the_queue_panel_narrows_the_page_in_wide_windows() {
        assert!(queue_beside(1280, 1.0));
        assert!(!queue_beside(899, 1.0));
        assert!(queue_beside(1800, 2.0), "900 logical px at 200%");
        assert!(!queue_beside(1600, 2.0));
        let l = with_queue(main_layout(1280, 800, 1.0), 1.0);
        assert_eq!(l.content, Rect { x: 72, y: 0, w: 868, h: 692 });
        let l = with_queue(main_layout(2560, 1600, 2.0), 2.0);
        assert_eq!(l.content.w, 2560 - 144 - 680);
        let tiny = with_queue(main_layout(400, 300, 1.0), 1.0);
        assert_eq!(tiny.content.w, 0, "never below zero");
    }
}
