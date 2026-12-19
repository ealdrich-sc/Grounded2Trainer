//! Colours and metrics of the WPF window (App.xaml brushes, MainWindow.xaml sizes; WPF units = egui points).

use eframe::egui::Color32;

pub const WINDOW: Color32 = Color32::from_rgb(0x16, 0x18, 0x1C);
pub const PANEL: Color32 = Color32::from_rgb(0x20, 0x23, 0x29);
pub const TITLE: Color32 = Color32::from_rgb(0x0F, 0x10, 0x13);
pub const LINE: Color32 = Color32::from_rgb(0x2E, 0x32, 0x3A);
pub const TEXT: Color32 = Color32::from_rgb(0xE4, 0xE6, 0xEA);
pub const DIM_TEXT: Color32 = Color32::from_rgb(0x8C, 0x92, 0x9C);
pub const ACCENT: Color32 = Color32::from_rgb(0x4C, 0xC3, 0x8A);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(0x2E, 0x7D, 0x57);
pub const ERROR: Color32 = Color32::from_rgb(0xFF, 0x64, 0x64);
pub const INPUT: Color32 = Color32::from_rgb(0x2A, 0x2E, 0x35);

pub const WINDOW_W: f32 = 1190.0;
pub const WINDOW_H: f32 = 720.0;
pub const BORDER: f32 = 1.0;
pub const TITLE_H: f32 = 40.0;

/// Main grid: margin 16,12; columns 190 | 20 | 460 | 24 | 460.
pub const GRID_MARGIN_X: f32 = 16.0;
pub const GRID_MARGIN_Y: f32 = 12.0;
pub const PANEL_W: f32 = 190.0;
/// 20 in the XAML; the WPF window actually places the option columns 2 px further right (measured).
pub const PANEL_GAP: f32 = 22.0;
pub const COLUMN_W: f32 = 460.0;
pub const COLUMN_GAP: f32 = 24.0;

pub const ROW_H: f32 = 25.0;
pub const GROUP_GAP: f32 = 16.0;
pub const HOTKEY_COL_W: f32 = 74.0;
pub const TOGGLE_COL_W: f32 = 56.0;

pub const FONT_SIZE: f32 = 12.5;
