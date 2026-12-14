pub mod actions;
pub mod app;
pub mod collectors;
pub mod config;
pub mod core;
pub mod event;
pub mod keys;
pub mod logs;
pub mod menu;
pub mod poller;
pub mod prices;
pub mod providers;
pub mod state;
pub mod tabs;
pub mod ui;
pub mod view;
pub mod wallpaper;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
