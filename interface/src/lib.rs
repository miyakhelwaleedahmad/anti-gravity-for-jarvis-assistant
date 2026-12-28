//! The JARVIS window. JARVIS itself (the TypeScript side) stays in charge;
//! this program only shows what JARVIS reports.

pub mod app;
pub mod camera;
pub mod companion;
pub mod desk;
#[cfg(windows)]
mod desktop_orb;
pub mod energy;
pub mod film;
pub mod link;
pub mod live;
pub mod orb;
pub mod parts;
pub mod pc_check;
pub mod picture;
pub mod screens;
pub mod settings;
pub mod smooth;
pub mod theme;
pub mod views;

pub use jarvis_link::single;
