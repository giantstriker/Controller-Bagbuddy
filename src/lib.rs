//! Controller Bagbuddy core library: headless navigation engine, C FFI, CLI/JSON-RPC, and optional GUI.

pub mod api;
#[cfg(feature = "gui")]
pub mod app;
pub mod cli;
pub mod config;
pub mod ffi;
pub mod i18n;
pub mod keys;
pub mod model;
pub mod overlay;
pub mod platform;
pub mod trajectory;
#[cfg(feature = "gui")]
pub mod ui;
pub mod workers;

pub use api::{BagbuddyCallbacks, BagbuddyEngine};
pub use i18n::UiLang;
pub use model::{Direction, FeaturePoint, GridResult, Layout, ProfileConfig, Region, StepOutcome};
pub use trajectory::{
    plan_trajectory, sample_landing_point, MouseMotionConfig, MouseTrajectoryMode,
    PlannedTrajectory, TrajectoryRng, TrajectoryStep,
};
