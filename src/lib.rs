pub mod app;
pub mod binary_io;
pub mod clipboard;
pub mod data;
pub mod deconv;
pub mod digitize;
pub mod export;
pub mod io;
pub mod kitty_plot;
pub mod matcher;
pub mod mixture;
pub mod processing;
pub mod svg_export;
pub mod theme;
pub mod ui;

#[cfg(feature = "gui")]
pub mod gui;
