//! A wallpaper tick copies the last frame back and redraws the pixels without allocating.

use hometop::view::Ui;
use hometop::wallpaper::canvas::Canvas;
use hometop::wallpaper::catalog::SceneInfo;
use hometop::wallpaper::mood::Mood;
use hometop::wallpaper::scenes::Scene;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call is passed straight to the system allocator; only a counter is added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        // SAFETY: the caller's contract for `alloc` is passed on unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract for `dealloc` is passed on unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        // SAFETY: the caller's contract for `realloc` is passed on unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// A scene that allocates nothing itself, so whatever is counted is the view's.
struct Plain;

impl Scene for Plain {
    fn id(&self) -> &str {
        "custom:plain"
    }
    fn name(&self) -> &str {
        "plain"
    }
    fn water(&self) -> bool {
        false
    }
    fn snows(&self) -> bool {
        false
    }
    fn draw(&mut self, canvas: &mut Canvas, seconds: f64, _mood: Mood) {
        canvas.fill(0x336699 + (seconds * 10.0) as u32);
    }
}

#[test]
fn a_wallpaper_tick_allocates_nothing() {
    let mut state = hometop::state::fixture_state();
    state.config.wallpaper.scene = "custom:plain".to_string();
    state.scenes.push(SceneInfo {
        id: "custom:plain".to_string(),
        name: "plain".to_string(),
        pond_fish: None,
    });
    let mut ui = Ui::default();
    ui.wallpaper.set_custom_scenes(vec![Box::new(Plain)]);
    let mut buf = Buffer::empty(Rect::new(0, 0, 200, 50));
    assert!(ui.draw(&mut buf, &mut state, None).animating);
    ui.request_wallpaper_frame();
    ui.draw(&mut buf, &mut state, None);
    let before = ALLOCATIONS.with(Cell::get);
    for _ in 0..8 {
        state.now += 125.0;
        ui.request_wallpaper_frame();
        assert!(ui.draw(&mut buf, &mut state, None).animating);
    }
    assert_eq!(ALLOCATIONS.with(Cell::get) - before, 0);
}
