//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 4.0;
pub const MARGIN: f32 = 8.0;
const EDGE_PAD: f32 = 6.0;
/// Height of the full-width docked Windows 11 taskbar.
pub const BAR_H: f32 = 48.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = BAR_H;

fn is_stat(i: Island) -> bool {
    matches!(i, Island::Cpu | Island::Memory | Island::Disk | Island::Network)
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let base_ctx = *ctx;
    let width_of = |i: Island| bar::size(st, sh, base_ctx, i).0;

    // Windows 11 left-aligned taskbar layout:
    // - Extreme left: Apps (Start + pinned/open apps), followed by active Pill (if non-empty)
    // - Right side (left-to-right): optional widgets -> System Tray -> unified System Stats button (beside Weather) -> Status (Weather + Quick Settings + Clock) -> ShowDesktop
    let has_apps = order.contains(&Island::Apps);
    let pill_w = if order.contains(&Island::Pill) { width_of(Island::Pill) } else { 0.0 };
    let show_pill = pill_w > 0.0 || grown.is_some_and(|(i, _)| i == Island::Pill);

    let mut extras: Vec<Item<Island>> = vec![];
    for &i in order {
        if !matches!(i, Island::Apps | Island::Pill | Island::Tray | Island::Status | Island::ShowDesktop) && !is_stat(i) {
            extras.push(Item { kind: i, w: width_of(i) });
        }
    }

    let mut right: Vec<Item<Island>> = vec![];
    let tray_w = width_of(Island::Tray);
    if tray_w > 0.0 {
        right.push(Item { kind: Island::Tray, w: tray_w });
    }
    if order.iter().any(|i| is_stat(*i)) {
        right.push(Item { kind: Island::Cpu, w: width_of(Island::Cpu) });
    }
    if order.contains(&Island::Status) {
        right.push(Item { kind: Island::Status, w: width_of(Island::Status) });
    }
    if order.contains(&Island::ShowDesktop) {
        right.push(Item { kind: Island::ShowDesktop, w: width_of(Island::ShowDesktop) });
    }

    let n = st.tasks_on(ctx.monitor).len();
    let span_w = |items: &[Item<Island>]| -> f32 {
        if items.is_empty() {
            0.0
        } else {
            items.iter().map(|i| i.w).sum::<f32>() + GAP * (items.len() as f32 - 1.0)
        }
    };

    loop {
        let extras_w = if extras.is_empty() { 0.0 } else { span_w(&extras) + GAP };
        let right_w = if right.is_empty() { 0.0 } else { span_w(&right) + GAP };
        let pill_space = if show_pill { pill_w + GAP } else { 0.0 };
        let least = 10.0 + bar::SLOT;
        let room = (ctx.w - EDGE_PAD * 2.0 - pill_space - extras_w - right_w).max(0.0);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: drop non-fixed extra widgets first.
        if !extras.is_empty() {
            extras.pop();
        } else {
            break;
        }
    }

    let mut placed: Vec<Placed<Island>> = Vec::with_capacity(2 + extras.len() + right.len());
    let mut lx = 0.0;
    if has_apps {
        let apps_w = bar::size(st, sh, *ctx, Island::Apps).0;
        placed.push(Placed { kind: Island::Apps, x: lx, w: apps_w });
        lx += apps_w + GAP;
    }
    if show_pill {
        placed.push(Placed { kind: Island::Pill, x: lx, w: pill_w.max(1.0) });
    }

    let right_all: Vec<Item<Island>> = extras.into_iter().chain(right).collect();
    let mut right_placed: Vec<Placed<Island>> = Vec::with_capacity(right_all.len());
    let mut rx = ctx.w;
    for i in right_all.iter().rev() {
        rx -= i.w;
        right_placed.push(Placed { kind: i.kind, x: rx.floor(), w: i.w });
        rx -= GAP;
    }
    right_placed.reverse();
    placed.extend(right_placed);

    if let Some((i, s)) = grown {
        let mid = placed.iter().position(|p| p.kind == Island::Apps).unwrap_or(placed.len() / 2);
        let at = placed.iter().position(|p| p.kind == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 0.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 1.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }

    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let bar_y = if bottom { ctx.h - BAR_H } else { 0.0 };
    let place = |p: Placed<Island>| {
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        let y = if grown.is_some_and(|(i, _)| i == p.kind) {
            if bottom {
                ctx.h - h
            } else {
                0.0
            }
        } else if h > BAR_H {
            if bottom {
                ctx.h - h - 4.0
            } else {
                4.0
            }
        } else {
            bar_y + ((BAR_H - h) / 2.0).round()
        };
        (p.kind, rect(p.x, y, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = BAR_H.max(bar::pill_height(st)) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - BAR_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom) - gap - s.1 } else { from.bottom().max(BAR_H) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                } else {
                    assert!(v.iter().any(|i| i.0 == Island::Apps));
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - BAR_H - 10.0);
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.last().copied().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - 1.0..=ctx.w).contains(&r.right()), "flush with right edge: {r:?}");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            for pair in v.windows(2) {
                assert!(pair[0].1.right() <= pair[1].1.x, "overlap on {w}: {:?} {:?}", pair[0], pair[1]);
            }
            assert!(v[0].1.x >= 0.0 && v.last().unwrap().1.right() <= w + 1.0, "bounds on {w}: {v:?}");
        }
        // On a wide screen with the default layout, Apps sits flush at x=0 and stats button sits beside Status (flush at right edge).
        let (mut ctx, default_st) = screen(1920.0, 1080.0);
        let v = islands(&default_st, &sh, &mut ctx, None);
        let apps = v.iter().find(|(i, _)| *i == Island::Apps).unwrap().1;
        assert_eq!(apps.x, 0.0, "Apps not flush at extreme left: {apps:?}");
        let cpu_idx = v.iter().position(|(i, _)| *i == Island::Cpu).unwrap();
        let status_idx = v.iter().position(|(i, _)| *i == Island::Status).unwrap();
        assert_eq!(cpu_idx + 1, status_idx, "Stats button should be right beside Status/Weather");
        assert!((v[status_idx].1.right() - 1920.0).abs() <= 1.0, "Status not flush at extreme right: {:?}", v[status_idx]);
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
