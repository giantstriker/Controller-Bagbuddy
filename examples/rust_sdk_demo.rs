//! Minimal headless Rust SDK integration example.
//!
//! Run with: `cargo run --example rust_sdk_demo`

use controller_bagbuddy::{
    plan_trajectory, BagbuddyCallbacks, BagbuddyEngine, MouseMotionConfig, MouseTrajectoryMode,
    StepOutcome, TrajectoryRng,
};
use std::path::PathBuf;
use std::sync::Arc;

struct HostCallbacks;

impl BagbuddyCallbacks for HostCallbacks {
    fn on_layout_switched(&self, layout_index: usize, layout_name: &str) {
        println!("[hook] layout switched -> #{layout_index} ({layout_name})");
    }

    fn on_region_selected(&self, region_index: usize, region_name: &str) {
        println!("[hook] region selected -> #{region_index} ({region_name})");
    }

    fn on_cell_moved(
        &self,
        region_index: usize,
        cell_index: usize,
        screen_x: i32,
        screen_y: i32,
    ) {
        println!(
            "[hook] cell moved -> region={region_index}, cell={cell_index}, screen=({screen_x}, {screen_y})"
        );
    }
}

const FALLBACK_PROFILE_JSON: &str = r#"{
  "layouts": [
    {
      "name": "Bag",
      "switch_key": "d",
      "res_w": "1920",
      "res_h": "1080",
      "feature_points": [],
      "regions": [
        {
          "name": "MainGrid",
          "rx1": 100, "ry1": 100, "rx2": 300, "ry2": 200,
          "cols": 2, "rows": 2, "cell_w": "100", "cell_h": "50",
          "origin": "center", "locked": false,
          "link_left": null, "link_right": 1, "link_up": null, "link_down": null
        },
        {
          "name": "SideGrid",
          "rx1": 400, "ry1": 100, "rx2": 600, "ry2": 200,
          "cols": 2, "rows": 2, "cell_w": "100", "cell_h": "50",
          "origin": "center", "locked": false,
          "link_left": 0, "link_right": null, "link_up": null, "link_down": null
        }
      ]
    },
    {
      "name": "Stash",
      "switch_key": "s",
      "res_w": "1920",
      "res_h": "1080",
      "feature_points": [],
      "regions": [
        {
          "name": "Vault",
          "rx1": 200, "ry1": 150, "rx2": 600, "ry2": 350,
          "cols": 4, "rows": 2, "cell_w": "100", "cell_h": "100",
          "origin": "center", "locked": false,
          "link_left": null, "link_right": null, "link_up": null, "link_down": null
        }
      ]
    }
  ],
  "hotkeys": {},
  "cross_region": true
}"#;

fn load_demo_engine() -> Result<BagbuddyEngine, String> {
    let default_config_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("configs")
        .join("default.json");
    if let Ok(profile_json) = std::fs::read_to_string(&default_config_path) {
        println!("Loaded profile from {}", default_config_path.display());
        BagbuddyEngine::from_json(&profile_json)
    } else {
        println!("Loaded embedded fallback profile JSON");
        BagbuddyEngine::from_json(FALLBACK_PROFILE_JSON)
    }
}

fn main() -> Result<(), String> {
    let mut engine = load_demo_engine()?;
    engine.set_callbacks(Some(Arc::new(HostCallbacks)));
    engine.set_image_size(Some((1920, 1080)));
    engine.set_cross_region(true);

    // Configure human-like fast trajectory mode (default) and ±2 px landing jitter.
    engine.set_trajectory_mode(MouseTrajectoryMode::HumanFast);
    engine.set_landing_jitter_px(2);
    let fast_motion = engine.mouse_motion_config();
    println!(
        "Mouse motion configured: mode={}, landing_jitter_px={}px, duration_scale={:.2}, arc_intensity={:.2}",
        fast_motion.mode.as_str(),
        fast_motion.landing_jitter_px,
        fast_motion.duration_scale,
        fast_motion.arc_intensity
    );

    // Preview a WindMouse (HumanNatural) trajectory plan headlessly without moving the OS cursor.
    engine.set_mouse_motion_config(MouseMotionConfig {
        mode: MouseTrajectoryMode::HumanNatural,
        landing_jitter_px: 3,
        duration_scale: 1.0,
        arc_intensity: 1.0,
    });
    let mut trajectory_rng = TrajectoryRng::from_seed(42);
    let sample_plan = plan_trajectory(
        150,
        125,
        450,
        275,
        engine.mouse_motion_config(),
        &mut trajectory_rng,
    );
    println!(
        "Previewed '{}' trajectory: {} steps -> final=({}, {})",
        engine.mouse_motion_config().mode.as_str(),
        sample_plan.steps.len(),
        sample_plan.final_x,
        sample_plan.final_y
    );

    // Restore crisp HumanFast mode with ±2 px landing jitter for runtime navigation.
    engine.set_trajectory_mode(MouseTrajectoryMode::HumanFast);
    engine.set_landing_jitter_px(2);

    println!(
        "Initial layout: #{} '{}' ({} layouts, {} regions)",
        engine.current_layout_index(),
        engine.current_layout().name,
        engine.layouts().len(),
        engine.regions().len()
    );
    if let Some((screen_x, screen_y)) = engine.current_screen_point() {
        println!("Initial cell screen point: ({screen_x}, {screen_y})");
    }

    // Step right enough times to walk across the first region and cross into its linked neighbor.
    let cols = engine.current_region().cols.max(1);
    for step_number in 1..=cols {
        match engine.step(1, 0) {
            StepOutcome::Moved {
                region_idx,
                cell_index,
                switched_region,
            } => {
                let (screen_x, screen_y) = engine.current_screen_point().unwrap_or((0, 0));
                println!(
                    "Step #{step_number} right -> region={region_idx}, cell={cell_index}, crossed={switched_region}, point=({screen_x}, {screen_y})"
                );
            }
            StepOutcome::BlockedAtEdge => println!("Step #{step_number} right -> blocked at edge"),
            StepOutcome::Empty => println!("Step #{step_number} right -> empty region"),
        }
    }

    // Switch to the second layout (if present), query its starting point, then switch back.
    if engine.layouts().len() > 1 && engine.switch_layout(1) {
        if let Some((screen_x, screen_y)) = engine.current_screen_point() {
            println!(
                "Switched layout '{}' initial screen point: ({screen_x}, {screen_y})",
                engine.current_layout().name
            );
        }
        let _ = engine.switch_layout(0);
    }

    let exported_json = engine.export_json()?;
    println!("Exported profile JSON ({} bytes)", exported_json.len());
    Ok(())
}
