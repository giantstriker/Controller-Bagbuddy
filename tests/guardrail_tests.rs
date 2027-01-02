//! Baseline guardrail tests covering core flows and boundary invariants prior to modularization.

use controller_bagbuddy::api::{BagbuddyCallbacks, BagbuddyEngine};
use controller_bagbuddy::cli::handle_rpc_line;
use controller_bagbuddy::config;
use controller_bagbuddy::ffi::{
    bagbuddy_create, bagbuddy_create_from_json, bagbuddy_current_layout, bagbuddy_current_region,
    bagbuddy_destroy, bagbuddy_detect_layout, bagbuddy_export_json, bagbuddy_free_string,
    bagbuddy_get_current_point, bagbuddy_layout_count, bagbuddy_load_profile,
    bagbuddy_move_to_current, bagbuddy_region_count, bagbuddy_save_profile,
    bagbuddy_select_region, bagbuddy_set_cross_region, bagbuddy_set_image_size,
    bagbuddy_set_mouse_active, bagbuddy_set_overlay, bagbuddy_step, bagbuddy_switch_layout,
    bagbuddy_version, BAGBUDDY_STEP_BLOCKED, BAGBUDDY_STEP_EMPTY, BAGBUDDY_STEP_MOVED,
    BAGBUDDY_STEP_SWITCHED_REGION,
};
use controller_bagbuddy::i18n::{load_ui_lang, save_ui_lang, UiLang};
use controller_bagbuddy::keys::{
    default_hotkeys, effective_key, hotkey_action_title, hotkey_short_title, is_cell_like_action,
    norm_keysym, normalize_loaded_hotkeys, pretty_key, vk_of, vk_to_keysym,
};
use controller_bagbuddy::model::{
    clear_region_links, compute_region, direction_by_centers, fix_region_links, link_regions_auto,
    parse_pos_float, preset_name_for, step_navigation, Direction, FeaturePoint, Layout,
    ProfileConfig, Region, StepOutcome, RES_PRESETS,
};
use controller_bagbuddy::overlay::OverlaySnapshot;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

/// RAII temp directory guard so every test runs in filesystem isolation and cleans up on drop.
struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("bagbuddy_guardrail_{tag}_{nanos}_{seq}"));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_region(
    name: &str,
    rect: (f64, f64, f64, f64),
    cols: usize,
    rows: usize,
    origin: &str,
) -> Region {
    let mut reg = Region {
        name: name.to_string(),
        rx1: rect.0,
        ry1: rect.1,
        rx2: rect.2,
        ry2: rect.3,
        cols,
        rows,
        cell_w: String::new(),
        cell_h: String::new(),
        origin: origin.to_string(),
        ..Default::default()
    };
    reg.auto_fill_cell_size();
    reg
}

fn two_layout_profile_json() -> String {
    r#"{
        "layouts": [
            {
                "name": "MainBag",
                "switch_key": "d",
                "res_w": "1920",
                "res_h": "1080",
                "feature_points": [],
                "regions": [
                    {
                        "name": "LeftGrid",
                        "rx1": 0, "ry1": 0, "rx2": 100, "ry2": 100,
                        "cols": 2, "rows": 2,
                        "cell_w": "50", "cell_h": "50",
                        "origin": "center",
                        "locked": false,
                        "link_left": null, "link_right": 1,
                        "link_up": null, "link_down": null
                    },
                    {
                        "name": "RightGrid",
                        "rx1": 200, "ry1": 0, "rx2": 350, "ry2": 100,
                        "cols": 3, "rows": 2,
                        "cell_w": "50", "cell_h": "50",
                        "origin": "center",
                        "locked": false,
                        "link_left": 0, "link_right": null,
                        "link_up": null, "link_down": null
                    }
                ]
            },
            {
                "name": "Stash",
                "switch_key": "s",
                "res_w": "2560",
                "res_h": "1440",
                "feature_points": [],
                "regions": [
                    {
                        "name": "StashGrid",
                        "rx1": 10, "ry1": 20, "rx2": 110, "ry2": 120,
                        "cols": 2, "rows": 2,
                        "cell_w": "50", "cell_h": "50",
                        "origin": "topleft",
                        "locked": false,
                        "link_left": null, "link_right": null,
                        "link_up": null, "link_down": null
                    }
                ]
            }
        ],
        "hotkeys": {
            "cell_left": "left",
            "cell_right": "right",
            "cell_up": "up",
            "cell_down": "down"
        },
        "cross_region": true
    }"#
    .to_string()
}

#[derive(Default)]
struct CallbackLog {
    layouts: Mutex<Vec<(usize, String)>>,
    regions: Mutex<Vec<(usize, String)>>,
    moves: Mutex<Vec<(usize, usize, i32, i32)>>,
    mouse_states: Mutex<Vec<bool>>,
    overlay_states: Mutex<Vec<bool>>,
    statuses: Mutex<Vec<String>>,
}

impl BagbuddyCallbacks for CallbackLog {
    fn on_layout_switched(&self, layout_idx: usize, layout_name: &str) {
        self.layouts
            .lock()
            .unwrap()
            .push((layout_idx, layout_name.to_string()));
    }

    fn on_region_selected(&self, region_idx: usize, region_name: &str) {
        self.regions
            .lock()
            .unwrap()
            .push((region_idx, region_name.to_string()));
    }

    fn on_cell_moved(&self, region_idx: usize, cell_index: usize, screen_x: i32, screen_y: i32) {
        self.moves
            .lock()
            .unwrap()
            .push((region_idx, cell_index, screen_x, screen_y));
    }

    fn on_mouse_active_changed(&self, active: bool) {
        self.mouse_states.lock().unwrap().push(active);
    }

    fn on_overlay_changed(&self, visible: bool) {
        self.overlay_states.lock().unwrap().push(visible);
    }

    fn on_status(&self, message: &str) {
        self.statuses.lock().unwrap().push(message.to_string());
    }
}

// ---------------------------------------------------------------------------
// Core Flow (a): Full multi-profile lifecycle
// ---------------------------------------------------------------------------

#[test]
fn flow_a_multi_profile_lifecycle_and_fallback() {
    let dir = TempDirGuard::new("flow_a");

    // 1. Initial load on empty directory initializes configs/default.json and active_config.json.
    let (active, mut prof) = config::load_active_profile(dir.path());
    assert_eq!(active, "default");
    assert_eq!(prof.layouts.len(), 1);
    assert_eq!(prof.layouts[0].name, "背包");
    assert!(config::config_path(dir.path(), "default").is_file());
    assert_eq!(config::read_active_config_name(dir.path()), "default");

    // 2. Save modified default profile and verify legacy hotkeys.json sync.
    prof.layouts[0].name = "MainDefault".to_string();
    prof.hotkeys.insert("toggle_mouse".to_string(), "f9".to_string());
    prof.cross_region = true;
    config::save_profile(dir.path(), "default", &prof).unwrap();
    assert!(config::legacy_hotkeys_file(dir.path()).is_file());
    let reloaded_default = config::load_profile(dir.path(), "default").unwrap();
    assert_eq!(reloaded_default.layouts[0].name, "MainDefault");
    assert_eq!(
        reloaded_default.hotkeys.get("toggle_mouse").map(String::as_str),
        Some("f9")
    );
    assert!(reloaded_default.cross_region);

    // 3. Save-as two additional named profiles and verify sorted listing.
    let mut elden = ProfileConfig::default();
    elden.layouts[0].name = "EldenBag".to_string();
    elden.layouts[0].res_w = "2560".to_string();
    elden.layouts[0].res_h = "1440".to_string();
    config::save_profile(dir.path(), "elden_ring", &elden).unwrap();

    let mut diablo = ProfileConfig::default();
    diablo.layouts[0].name = "DiabloBag".to_string();
    config::save_profile(dir.path(), "diablo4", &diablo).unwrap();

    assert_eq!(
        config::list_config_names(dir.path()),
        vec!["default", "diablo4", "elden_ring"]
    );
    assert_eq!(config::read_active_config_name(dir.path()), "diablo4");

    // 4. Switch active profile via BagbuddyEngine and confirm persistence + state reload.
    let mut engine = BagbuddyEngine::new(dir.path());
    assert_eq!(engine.active_config(), "diablo4");
    assert_eq!(engine.current_layout().name, "DiabloBag");

    engine.load_profile("elden_ring").unwrap();
    assert_eq!(engine.active_config(), "elden_ring");
    assert_eq!(engine.current_layout().name, "EldenBag");
    assert_eq!(engine.current_layout().target_resolution(), (2560, 1440));
    assert_eq!(config::read_active_config_name(dir.path()), "elden_ring");

    // Plain JSON string format in active_config.json is also accepted.
    std::fs::write(config::active_config_file(dir.path()), "\"diablo4\"").unwrap();
    assert_eq!(config::read_active_config_name(dir.path()), "diablo4");

    // 5. Delete active profile and verify silent no-op for nonexistent delete.
    config::write_active_config_name(dir.path(), "elden_ring");
    config::delete_profile(dir.path(), "elden_ring").unwrap();
    config::delete_profile(dir.path(), "does_not_exist").unwrap();
    assert!(!config::config_path(dir.path(), "elden_ring").exists());
    assert_eq!(
        config::list_config_names(dir.path()),
        vec!["default", "diablo4"]
    );

    // 6. Active profile missing on disk -> load_active_profile falls back to first sorted profile.
    let (fallback_name, fallback_prof) = config::load_active_profile(dir.path());
    assert_eq!(fallback_name, "default");
    assert_eq!(fallback_prof.layouts[0].name, "MainDefault");
    assert_eq!(config::read_active_config_name(dir.path()), "default");
}

// ---------------------------------------------------------------------------
// Core Flow (b): Grid computation & screen projection
// ---------------------------------------------------------------------------

#[test]
fn flow_b_grid_computation_normalize_and_screen_projection() {
    // Auto cell_w/cell_h in center vs topleft origin modes.
    let reg_auto = Region {
        name: "GridA".to_string(),
        rx1: 100.0,
        ry1: 50.0,
        rx2: 220.0,
        ry2: 110.0,
        cols: 3,
        rows: 2,
        cell_w: String::new(),
        cell_h: String::new(),
        origin: "center".to_string(),
        ..Default::default()
    };
    let g_center = compute_region(&reg_auto);
    assert_eq!(g_center.cols, 3);
    assert_eq!(g_center.rows, 2);
    assert_eq!(g_center.cell_w, 40.0);
    assert_eq!(g_center.cell_h, 30.0);
    assert_eq!(g_center.step_x, 40.0);
    assert_eq!(g_center.step_y, 30.0);
    assert_eq!(g_center.region, [100.0, 50.0, 220.0, 110.0]);
    assert_eq!(
        g_center.points,
        vec![
            [120.0, 65.0],
            [160.0, 65.0],
            [200.0, 65.0],
            [120.0, 95.0],
            [160.0, 95.0],
            [200.0, 95.0],
        ]
    );

    let mut reg_tl = reg_auto.clone();
    reg_tl.origin = "topleft".to_string();
    let g_tl = compute_region(&reg_tl);
    assert_eq!(
        g_tl.points,
        vec![
            [100.0, 50.0],
            [140.0, 50.0],
            [180.0, 50.0],
            [100.0, 80.0],
            [140.0, 80.0],
            [180.0, 80.0],
        ]
    );

    // Explicit cell_w/cell_h overrides box/count division.
    let mut reg_explicit = reg_auto.clone();
    reg_explicit.cell_w = "45.5".to_string();
    reg_explicit.cell_h = "32.25".to_string();
    let g_exp = compute_region(&reg_explicit);
    assert_eq!(g_exp.cell_w, 45.5);
    assert_eq!(g_exp.cell_h, 32.25);
    assert_eq!(g_exp.points[0], [122.75, 66.13]);
    assert_eq!(g_exp.points[5], [213.75, 98.38]);

    // auto_fill_cell_size formats exact integers, clean decimals, and 3-decimal repeating fractions.
    let mut r_fmt = Region {
        rx1: 0.0,
        ry1: 0.0,
        rx2: 100.0,
        ry2: 100.0,
        cols: 3,
        rows: 8,
        ..Default::default()
    };
    r_fmt.auto_fill_cell_size();
    assert_eq!(r_fmt.cell_w, "33.333");
    assert_eq!(r_fmt.cell_h, "12.5");

    // normalize_rect preserves valid rects and clamps out-of-bounds rects to image size.
    let mut r_norm = Region {
        rx1: 10.0,
        ry1: 20.0,
        rx2: 110.0,
        ry2: 120.0,
        ..Default::default()
    };
    r_norm.normalize_rect(Some((1920, 1080)));
    assert_eq!(r_norm.rect(), (10.0, 20.0, 110.0, 120.0));

    // Layout::scale_to_screen & image_to_screen across multiple target resolutions.
    let lay_1080 = Layout {
        res_w: "1920".into(),
        res_h: "1080".into(),
        ..Default::default()
    };
    assert_eq!(lay_1080.scale_to_screen(960.0, 540.0, Some((1920, 1080))), (960.0, 540.0));
    assert_eq!(lay_1080.image_to_screen(960.0, 540.0, None), (960, 540));

    let lay_2k = Layout {
        res_w: "2560".into(),
        res_h: "1440".into(),
        ..Default::default()
    };
    assert_eq!(lay_2k.image_to_screen(960.0, 540.0, Some((1920, 1080))), (1280, 720));

    let lay_4k = Layout {
        res_w: "3840".into(),
        res_h: "2160".into(),
        ..Default::default()
    };
    assert_eq!(lay_4k.image_to_screen(100.0, 250.0, Some((1920, 1080))), (200, 500));

    let lay_720 = Layout {
        res_w: "1280".into(),
        res_h: "720".into(),
        ..Default::default()
    };
    assert_eq!(lay_720.image_to_screen(1280.0, 720.0, Some((2560, 1440))), (640, 360));

    // Non-uniform aspect ratio (16:9 screenshot -> 21:9 ultrawide target).
    let lay_uw = Layout {
        res_w: "3440".into(),
        res_h: "1440".into(),
        regions: vec![reg_auto],
        ..Default::default()
    };
    let (uw_x, uw_y) = lay_uw.scale_to_screen(960.0, 540.0, Some((1920, 1080)));
    assert!((uw_x - 1720.0).abs() < 1e-6);
    assert!((uw_y - 720.0).abs() < 1e-6);
    assert_eq!(lay_uw.image_to_screen(960.0, 540.0, Some((1920, 1080))), (1720, 720));

    // Zero image dimensions guard against division by zero.
    assert_eq!(lay_2k.scale_to_screen(123.0, 456.0, Some((0, 0))), (123.0, 456.0));

    // OverlaySnapshot projects borders and interior grid lines consistently.
    let snap = OverlaySnapshot::from_layout(&lay_uw, 0, Some((1920, 1080)));
    assert_eq!(snap.regions.len(), 1);
    assert!(snap.regions[0].active);
    assert_eq!(snap.regions[0].v_lines.len(), 2);
    assert_eq!(snap.regions[0].h_lines.len(), 1);
}

// ---------------------------------------------------------------------------
// Core Flow (c): Cross-region linking & multi-hop navigation
// ---------------------------------------------------------------------------

#[test]
fn flow_c_cross_region_linking_multihop_and_wrapping() {
    // 4-region arrangement: Center(0), Left(1), Right(2), Down(3), Up(4).
    let mut regions = vec![
        make_region("Center", (200.0, 200.0, 300.0, 300.0), 4, 4, "center"),
        make_region("Left", (0.0, 200.0, 100.0, 300.0), 2, 2, "center"),
        make_region("Right", (400.0, 200.0, 500.0, 300.0), 2, 2, "center"),
        make_region("Down", (200.0, 400.0, 300.0, 500.0), 2, 3, "center"),
        make_region("Up", (200.0, 0.0, 300.0, 100.0), 2, 2, "center"),
    ];

    assert_eq!(link_regions_auto(&mut regions, 0, 1), Some((Direction::Left, None)));
    assert_eq!(link_regions_auto(&mut regions, 0, 2), Some((Direction::Right, None)));
    assert_eq!(link_regions_auto(&mut regions, 0, 3), Some((Direction::Down, None)));
    assert_eq!(link_regions_auto(&mut regions, 0, 4), Some((Direction::Up, None)));

    // Verify symmetric bidirectional links.
    assert_eq!(regions[0].link_left, Some(1));
    assert_eq!(regions[1].link_right, Some(0));
    assert_eq!(regions[0].link_right, Some(2));
    assert_eq!(regions[2].link_left, Some(0));
    assert_eq!(regions[0].link_down, Some(3));
    assert_eq!(regions[3].link_up, Some(0));
    assert_eq!(regions[0].link_up, Some(4));
    assert_eq!(regions[4].link_down, Some(0));

    // Overwriting an existing directional link returns the previously linked target index.
    let mut regions_ow = vec![
        make_region("A", (0.0, 0.0, 100.0, 100.0), 2, 2, "center"),
        make_region("B", (200.0, 0.0, 300.0, 100.0), 2, 2, "center"),
        make_region("C", (400.0, 0.0, 500.0, 100.0), 2, 2, "center"),
    ];
    assert_eq!(link_regions_auto(&mut regions_ow, 0, 1), Some((Direction::Right, None)));
    assert_eq!(link_regions_auto(&mut regions_ow, 0, 2), Some((Direction::Right, Some(1))));

    // Row clamping when moving Right from Center (4x4, row=3, col=3 -> idx 15) into Right (2x2).
    // Entry side is "left" -> row clamped to min(3, 1)=1, col=0 -> cell_index = 1*2 + 0 = 2.
    assert_eq!(
        step_navigation(&regions, 0, 15, true, 1, 0),
        StepOutcome::Moved {
            region_idx: 2,
            cell_index: 2,
            switched_region: true,
        }
    );

    // Multi-hop back Left from Right(idx 2 -> row 1, col 0) -> Center(4x4, entry "right" -> row 1, col 3 -> idx 7).
    assert_eq!(
        step_navigation(&regions, 2, 2, true, -1, 0),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 7,
            switched_region: true,
        }
    );

    // Col clamping when moving Down from Center (4x4, row=3, col=3 -> idx 15) into Down (2x3).
    // Entry side is "top" -> col clamped to min(3, 1)=1, row=0 -> cell_index = 1.
    assert_eq!(
        step_navigation(&regions, 0, 15, true, 0, 1),
        StepOutcome::Moved {
            region_idx: 3,
            cell_index: 1,
            switched_region: true,
        }
    );

    // Col clamping when moving Up from Center (4x4, row=0, col=3 -> idx 3) into Up (2x2).
    // Entry side is "bottom" -> col clamped to min(3, 1)=1, row=1 -> cell_index = 1*2 + 1 = 3.
    assert_eq!(
        step_navigation(&regions, 0, 3, true, 0, -1),
        StepOutcome::Moved {
            region_idx: 4,
            cell_index: 3,
            switched_region: true,
        }
    );

    // Edge blocking when cross_region=true and target side has no link.
    assert_eq!(step_navigation(&regions, 1, 0, true, -1, 0), StepOutcome::BlockedAtEdge);
    assert_eq!(step_navigation(&regions, 4, 0, true, 0, -1), StepOutcome::BlockedAtEdge);

    // Modulo wrapping in all 4 directions when cross_region=false (Center 4x4).
    assert_eq!(
        step_navigation(&regions, 0, 0, false, -1, 0),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 3,
            switched_region: false,
        }
    );
    assert_eq!(
        step_navigation(&regions, 0, 3, false, 1, 0),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 0,
            switched_region: false,
        }
    );
    assert_eq!(
        step_navigation(&regions, 0, 1, false, 0, -1),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 13,
            switched_region: false,
        }
    );
    assert_eq!(
        step_navigation(&regions, 0, 13, false, 0, 1),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 1,
            switched_region: false,
        }
    );

    // Nearest-neighbor selection & equidistant tie-breaking by lowest region index.
    let mut tie_regions = vec![
        make_region("Origin", (0.0, 100.0, 100.0, 200.0), 2, 2, "center"),
        make_region("NearRightA", (200.0, 50.0, 300.0, 150.0), 2, 2, "center"),
        make_region("NearRightB", (200.0, 150.0, 300.0, 250.0), 2, 2, "center"),
        make_region("FarRight", (500.0, 100.0, 600.0, 200.0), 2, 2, "center"),
    ];
    assert_eq!(direction_by_centers(&tie_regions[0], &tie_regions[1]), Direction::Right);
    assert_eq!(direction_by_centers(&tie_regions[0], &tie_regions[2]), Direction::Right);
    assert_eq!(direction_by_centers(&tie_regions[0], &tie_regions[3]), Direction::Right);

    // FarRight (3) vs NearRightB (2): closer distance (2) must win.
    tie_regions[0].link_right = Some(3);
    tie_regions[0].link_down = Some(2);
    assert_eq!(
        step_navigation(&tie_regions, 0, 1, true, 1, 0),
        StepOutcome::Moved {
            region_idx: 2,
            cell_index: 0,
            switched_region: true,
        }
    );

    // NearRightA (1) and NearRightB (2) are equidistant from Origin (0): lower index (1) wins.
    tie_regions[0].link_up = Some(1);
    assert_eq!(
        step_navigation(&tie_regions, 0, 1, true, 1, 0),
        StepOutcome::Moved {
            region_idx: 1,
            cell_index: 0,
            switched_region: true,
        }
    );

    // clear_region_links disconnects both outgoing and incoming links for target without disturbing others.
    let mut cl_regions = vec![
        make_region("R0", (0.0, 0.0, 100.0, 100.0), 2, 2, "center"),
        make_region("R1", (200.0, 0.0, 300.0, 100.0), 2, 2, "center"),
        make_region("R2", (400.0, 0.0, 500.0, 100.0), 2, 2, "center"),
    ];
    link_regions_auto(&mut cl_regions, 0, 1);
    link_regions_auto(&mut cl_regions, 1, 2);
    clear_region_links(&mut cl_regions, 0);
    assert_eq!(cl_regions[0].link_right, None);
    assert_eq!(cl_regions[1].link_left, None);
    assert_eq!(cl_regions[1].link_right, Some(2));
    assert_eq!(cl_regions[2].link_left, Some(1));
    // Out-of-bounds clear is a safe no-op.
    clear_region_links(&mut cl_regions, 99);

    // fix_region_links on deleting index 0 shifts surviving indices down by 1.
    let mut del_regions = vec![
        Region::default(),
        Region::default(),
        Region::default(),
        Region::default(),
    ];
    del_regions[1].link_left = Some(0);
    del_regions[1].link_right = Some(2);
    del_regions[2].link_left = Some(1);
    del_regions[2].link_right = Some(3);
    del_regions[3].link_left = Some(2);
    del_regions.remove(0);
    fix_region_links(&mut del_regions, Some(0));
    assert_eq!(del_regions[0].link_left, None);
    assert_eq!(del_regions[0].link_right, Some(1));
    assert_eq!(del_regions[1].link_left, Some(0));
    assert_eq!(del_regions[1].link_right, Some(2));
    assert_eq!(del_regions[2].link_left, Some(1));

    // Deleting last element clears references to it.
    let last = del_regions.len() - 1;
    del_regions.remove(last);
    fix_region_links(&mut del_regions, Some(last));
    assert_eq!(del_regions[1].link_right, None);
}

// ---------------------------------------------------------------------------
// Core Flow (d): Feature-point color matching, hotkeys & RES_PRESETS
// ---------------------------------------------------------------------------

#[test]
fn flow_d_feature_points_hotkeys_and_res_presets() {
    // FeaturePoint RGB tolerance boundaries & u8 extremes without overflow/underflow.
    let fp = FeaturePoint {
        x: 12.345,
        y: 67.894,
        r: 100,
        g: 150,
        b: 200,
        tol: 15,
    }
    .normalized();
    assert_eq!((fp.x, fp.y), (12.35, 67.89));
    assert!(fp.matches_rgb((100, 150, 200)));
    assert!(fp.matches_rgb((115, 165, 215)));
    assert!(fp.matches_rgb((85, 135, 185)));
    assert!(!fp.matches_rgb((116, 150, 200)));
    assert!(!fp.matches_rgb((100, 134, 200)));
    assert!(!fp.matches_rgb((100, 150, 216)));

    let fp_exact = FeaturePoint {
        x: 0.0,
        y: 0.0,
        r: 0,
        g: 255,
        b: 128,
        tol: 0,
    };
    assert!(fp_exact.matches_rgb((0, 255, 128)));
    assert!(!fp_exact.matches_rgb((1, 255, 128)));
    assert!(!fp_exact.matches_rgb((0, 254, 128)));

    let fp_max = FeaturePoint {
        x: 0.0,
        y: 0.0,
        r: 0,
        g: 0,
        b: 0,
        tol: 255,
    };
    assert!(fp_max.matches_rgb((255, 255, 255)));

    // norm_keysym aliases & trimming.
    for (raw, expected) in [
        ("  KP_Left ", "left"),
        ("kp_right", "right"),
        ("KP_UP", "up"),
        ("kp_down", "down"),
        ("KP_Enter", "return"),
        ("KP_Add", "plus"),
        ("KP_Subtract", "minus"),
        ("PageUp", "prior"),
        ("PageDown", "next"),
        ("Enter", "return"),
        ("Esc", "escape"),
        ("F12", "f12"),
    ] {
        assert_eq!(norm_keysym(raw), expected, "norm_keysym({raw})");
    }

    // vk_of -> vk_to_keysym roundtrip across arrows, control, OEM, F-keys, numpad, alnum.
    for (sym, vk) in [
        ("left", 0x25u16),
        ("up", 0x26),
        ("right", 0x27),
        ("down", 0x28),
        ("space", 0x20),
        ("tab", 0x09),
        ("escape", 0x1B),
        ("return", 0x0D),
        ("backspace", 0x08),
        ("delete", 0x2E),
        ("insert", 0x2D),
        ("home", 0x24),
        ("end", 0x23),
        ("prior", 0x21),
        ("next", 0x22),
        ("equal", 0xBB),
        ("minus", 0xBD),
        ("bracketleft", 0xDB),
        ("bracketright", 0xDD),
        ("comma", 0xBC),
        ("period", 0xBE),
        ("slash", 0xBF),
        ("backslash", 0xDC),
        ("semicolon", 0xBA),
        ("apostrophe", 0xDE),
        ("grave", 0xC0),
        ("f1", 0x70),
        ("f12", 0x7B),
        ("numpad0", 0x60),
        ("numpad9", 0x69),
        ("0", 0x30),
        ("9", 0x39),
        ("a", 0x41),
        ("z", 0x5A),
    ] {
        assert_eq!(vk_of(sym), vk, "vk_of({sym})");
        assert_eq!(vk_to_keysym(vk).as_deref(), Some(sym), "vk_to_keysym({vk:#x})");
    }
    assert_eq!(vk_of("plus"), 0xBB);
    assert_eq!(vk_of("kp_5"), 0x65);
    assert_eq!(vk_of("unknown_key"), 0);
    assert_eq!(vk_to_keysym(0x00), None);
    assert_eq!(vk_to_keysym(0xFF), None);

    // pretty_key formatting.
    assert_eq!(pretty_key(""), "");
    assert_eq!(pretty_key("left"), "←");
    assert_eq!(pretty_key("right"), "→");
    assert_eq!(pretty_key("up"), "↑");
    assert_eq!(pretty_key("down"), "↓");
    assert_eq!(pretty_key("PageUp"), "PageUp");
    assert_eq!(pretty_key("PageDown"), "PageDown");
    assert_eq!(pretty_key("Enter"), "Enter");
    assert_eq!(pretty_key("Esc"), "Esc");
    assert_eq!(pretty_key("bracketleft"), "[");
    assert_eq!(pretty_key("bracketright"), "]");
    assert_eq!(pretty_key("kp_3"), "小键盘3");
    assert_eq!(pretty_key("f7"), "F7");
    assert_eq!(pretty_key("q"), "Q");

    // Legacy region_* migration: fills empty prev/next_region and empty cell_*, clears legacy slots.
    let mut legacy = BTreeMap::new();
    legacy.insert("prev_region".into(), String::new());
    legacy.insert("next_region".into(), String::new());
    legacy.insert("cell_left".into(), String::new());
    legacy.insert("cell_right".into(), String::new());
    legacy.insert("cell_up".into(), String::new());
    legacy.insert("cell_down".into(), String::new());
    legacy.insert("region_left".into(), "A".into());
    legacy.insert("region_right".into(), "D".into());
    legacy.insert("region_up".into(), "W".into());
    legacy.insert("region_down".into(), String::new());
    legacy.insert("unknown_action".into(), "x".into());

    let migrated = normalize_loaded_hotkeys(Some(&legacy));
    assert_eq!(migrated.get("prev_region").map(String::as_str), Some("a"));
    assert_eq!(migrated.get("next_region").map(String::as_str), Some("d"));
    assert_eq!(migrated.get("cell_left").map(String::as_str), Some("a"));
    assert_eq!(migrated.get("cell_right").map(String::as_str), Some("d"));
    assert_eq!(migrated.get("cell_up").map(String::as_str), Some("w"));
    assert_eq!(migrated.get("cell_down").map(String::as_str), Some("down"));
    for k in ["region_left", "region_right", "region_up", "region_down"] {
        assert_eq!(migrated.get(k).map(String::as_str), Some(""));
    }
    assert!(!migrated.contains_key("unknown_action"));

    // Existing prev/next_region values are preserved (not overwritten by legacy region_*).
    let mut preserve = BTreeMap::new();
    preserve.insert("prev_region".into(), "f1".into());
    preserve.insert("next_region".into(), "f2".into());
    preserve.insert("region_left".into(), "a".into());
    preserve.insert("region_right".into(), "d".into());
    let preserved = normalize_loaded_hotkeys(Some(&preserve));
    assert_eq!(preserved.get("prev_region").map(String::as_str), Some("f1"));
    assert_eq!(preserved.get("next_region").map(String::as_str), Some("f2"));
    assert_eq!(normalize_loaded_hotkeys(None), default_hotkeys());

    // effective_key fallback & helper queries.
    let mut empty_map = BTreeMap::new();
    empty_map.insert("cell_left".into(), String::new());
    empty_map.insert("toggle_mouse".into(), "f8".into());
    assert_eq!(effective_key(&empty_map, "cell_left"), "left");
    assert_eq!(effective_key(&empty_map, "toggle_mouse"), "f8");
    assert_eq!(effective_key(&empty_map, "unknown"), "");
    assert!(is_cell_like_action("cell_left"));
    assert!(is_cell_like_action("next_region"));
    assert!(!is_cell_like_action("toggle_mouse"));
    assert_ne!(hotkey_action_title(UiLang::En, "toggle_mouse"), "?");
    assert_ne!(hotkey_short_title(UiLang::Zh, "cell_home"), "?");
    assert_eq!(hotkey_action_title(UiLang::En, "no_such_action"), "?");

    // RES_PRESETS roundtrip lookup.
    let mut non_custom_count = 0;
    for &(name, w, h) in RES_PRESETS {
        if w > 0 && h > 0 {
            non_custom_count += 1;
            assert_eq!(preset_name_for(w, h), name);
        } else {
            assert_eq!(preset_name_for(w, h), "自定义");
        }
    }
    assert!(non_custom_count >= 9);
    assert_eq!(preset_name_for(1234, 567), "自定义");
}

// ---------------------------------------------------------------------------
// Core Flow (e): Embeddable SDK, C ABI FFI, and JSON-RPC
// ---------------------------------------------------------------------------

#[test]
fn flow_e_sdk_callbacks_ffi_and_json_rpc_roundtrip() {
    // Part 1: Rust SDK (BagbuddyEngine + BagbuddyCallbacks)
    let dir = TempDirGuard::new("flow_e_sdk");
    let mut engine = BagbuddyEngine::new(dir.path());
    let log = Arc::new(CallbackLog::default());
    engine.set_callbacks(Some(log.clone()));

    engine.set_language(UiLang::En);
    assert_eq!(engine.ui_lang(), UiLang::En);
    assert_eq!(load_ui_lang(dir.path()), UiLang::En);

    engine.set_hotkey("toggle_mouse", "F9");
    assert_eq!(engine.hotkeys().get("toggle_mouse").map(String::as_str), Some("f9"));
    engine.set_global_lock(false);
    assert!(!engine.is_global_lock());
    // Call with false to verify callback firing without creating OS overlay windows or elevating priority.
    engine.set_mouse_active(false);
    engine.set_overlay(false);
    assert_eq!(engine.poll_events(), 0);

    let l_idx = engine.add_layout(Layout {
        name: "BattleBag".into(),
        res_w: "1920".into(),
        res_h: "1080".into(),
        regions: vec![make_region("R0", (0.0, 0.0, 100.0, 100.0), 2, 2, "center")],
        ..Default::default()
    });
    assert_eq!(l_idx, 1);
    let r_idx = engine.add_region(make_region("R1", (200.0, 0.0, 300.0, 100.0), 2, 2, "center"));
    assert_eq!(r_idx, 1);
    assert!(engine.select_region(0));
    assert_eq!(engine.link_regions(0, 1), Some((Direction::Right, None)));
    assert!(engine.is_cross_region());

    engine.set_image_size(Some((1920, 1080)));
    assert_eq!(engine.current_screen_point(), Some((25, 25)));
    assert_eq!(
        engine.step(1, 0),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 1,
            switched_region: false,
        }
    );
    assert_eq!(
        engine.step(1, 0),
        StepOutcome::Moved {
            region_idx: 1,
            cell_index: 0,
            switched_region: true,
        }
    );
    assert_eq!(engine.current_screen_point(), Some((225, 25)));
    assert_eq!(engine.step(0, -1), StepOutcome::BlockedAtEdge);

    assert!(engine.clear_region_links(0));
    engine.set_cross_region(false);
    assert_eq!(
        engine.step(-1, 0),
        StepOutcome::Moved {
            region_idx: 1,
            cell_index: 1,
            switched_region: false,
        }
    );

    engine.save_profile().unwrap();
    let exported = engine.export_json().unwrap();
    let restored = BagbuddyEngine::from_json(&exported).unwrap();
    assert_eq!(restored.layouts().len(), engine.layouts().len());
    assert_eq!(restored.layouts()[1].name, "BattleBag");

    assert!(!log.layouts.lock().unwrap().is_empty());
    assert!(!log.regions.lock().unwrap().is_empty());
    assert_eq!(log.moves.lock().unwrap().len(), 3);
    assert_eq!(*log.mouse_states.lock().unwrap(), vec![false]);
    assert_eq!(*log.overlay_states.lock().unwrap(), vec![false]);
    assert!(!log.statuses.lock().unwrap().is_empty());

    // Part 2: C ABI FFI full lifecycle
    let ver = unsafe { CStr::from_ptr(bagbuddy_version()).to_str().unwrap() };
    assert_eq!(ver, env!("CARGO_PKG_VERSION"));

    let json_c = CString::new(two_layout_profile_json()).unwrap();
    unsafe {
        let h = bagbuddy_create_from_json(json_c.as_ptr());
        assert!(!h.is_null());
        assert_eq!(bagbuddy_layout_count(h), 2);
        assert_eq!(bagbuddy_current_layout(h), 0);
        assert_eq!(bagbuddy_region_count(h), 2);
        assert_eq!(bagbuddy_current_region(h), 0);

        // Set 960x540 screenshot against 1920x1080 target -> 2x scale.
        bagbuddy_set_image_size(h, 960, 540);
        let p_scaled = bagbuddy_get_current_point(h);
        assert_eq!(p_scaled.valid, 1);
        assert_eq!((p_scaled.x, p_scaled.y), (50, 50));

        // Reset image size with (0, 0) -> 1:1 mapping.
        bagbuddy_set_image_size(h, 0, 0);
        let p0 = bagbuddy_get_current_point(h);
        assert_eq!((p0.valid, p0.x, p0.y), (1, 25, 25));

        let s1 = bagbuddy_step(h, 1, 0);
        assert_eq!(s1.status, BAGBUDDY_STEP_MOVED);
        assert_eq!((s1.region_idx, s1.cell_index, s1.screen_x, s1.screen_y), (0, 1, 75, 25));

        let s2 = bagbuddy_step(h, 1, 0);
        assert_eq!(s2.status, BAGBUDDY_STEP_SWITCHED_REGION);
        assert_eq!((s2.region_idx, s2.cell_index, s2.screen_x, s2.screen_y), (1, 0, 225, 25));

        let s3 = bagbuddy_step(h, 0, -1);
        assert_eq!(s3.status, BAGBUDDY_STEP_BLOCKED);

        bagbuddy_set_cross_region(h, 0);
        let s4 = bagbuddy_step(h, -1, 0);
        assert_eq!(s4.status, BAGBUDDY_STEP_MOVED);
        assert_eq!((s4.region_idx, s4.cell_index), (1, 2));

        assert_eq!(bagbuddy_select_region(h, 0), 1);
        assert_eq!(bagbuddy_current_region(h), 0);
        assert_eq!(bagbuddy_switch_layout(h, 1), 1);
        assert_eq!(bagbuddy_current_layout(h), 1);
        let p_stash = bagbuddy_get_current_point(h);
        assert_eq!((p_stash.valid, p_stash.x, p_stash.y), (1, 10, 20));

        let out_ptr = bagbuddy_export_json(h);
        assert!(!out_ptr.is_null());
        let out_val: Value =
            serde_json::from_str(CStr::from_ptr(out_ptr).to_str().unwrap()).unwrap();
        assert_eq!(out_val["layouts"].as_array().unwrap().len(), 2);
        bagbuddy_free_string(out_ptr);
        bagbuddy_destroy(h);
    }

    let ffi_dir = TempDirGuard::new("flow_e_ffi_disk");
    let ffi_dir_c = CString::new(ffi_dir.path().to_string_lossy().as_ref()).unwrap();
    let default_c = CString::new("default").unwrap();
    unsafe {
        let h = bagbuddy_create(ffi_dir_c.as_ptr());
        assert!(!h.is_null());
        assert_eq!(bagbuddy_save_profile(h), 1);
        assert_eq!(bagbuddy_load_profile(h, default_c.as_ptr()), 1);
        bagbuddy_destroy(h);
    }

    // Part 3: JSON-RPC handle_rpc_line full command roundtrip + id passthrough + quit
    let rpc_dir = TempDirGuard::new("flow_e_rpc");
    let seed = BagbuddyEngine::from_json(&two_layout_profile_json()).unwrap();
    config::save_profile(rpc_dir.path(), "default", &seed.profile_payload()).unwrap();
    let mut rpc_eng = BagbuddyEngine::new(rpc_dir.path());

    let call = |eng: &mut BagbuddyEngine, req: &str| -> (Value, bool) {
        let (raw, quit) = handle_rpc_line(eng, req);
        (serde_json::from_str(&raw).unwrap(), quit)
    };

    let (v, q) = call(&mut rpc_eng, r#"{"cmd":"status","id":42}"#);
    assert!(!q);
    assert_eq!(v["ok"], true);
    assert_eq!(v["id"], 42);
    assert_eq!(v["layout_count"], 2);
    assert_eq!(v["region_count"], 2);
    assert_eq!(v["cross_region"], true);

    let (v, _) = call(
        &mut rpc_eng,
        r#"{"cmd":"set_image_size","width":960,"height":540,"id":"img1"}"#,
    );
    assert_eq!(v["ok"], true);
    assert_eq!(v["id"], "img1");
    assert_eq!(v["image_size"], json!([960, 540]));

    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"get_point","id":{"tag":"pt"}}"#);
    assert_eq!(v["id"], json!({"tag": "pt"}));
    assert_eq!(v["point"], json!({"valid": true, "x": 50, "y": 50}));

    // Clearing image size restores 1:1 mapping.
    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"set_image_size","width":0,"height":0}"#);
    assert_eq!(v["image_size"], Value::Null);

    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"step","dcol":1,"drow":0,"id":[1,2]}"#);
    assert_eq!(v["id"], json!([1, 2]));
    assert_eq!(v["outcome"], "moved");
    assert_eq!(v["cell_index"], 1);
    assert_eq!(v["point"], json!({"valid": true, "x": 75, "y": 25}));

    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"step","dcol":1,"drow":0}"#);
    assert_eq!(v["outcome"], "switched_region");
    assert_eq!(v["switched_region"], true);
    assert_eq!(v["region_idx"], 1);

    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"step","dcol":0,"drow":-1}"#);
    assert_eq!(v["outcome"], "blocked");

    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"set_cross_region","on":false}"#);
    assert_eq!(v["cross_region"], false);
    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"set_mouse","on":false}"#);
    assert_eq!(v["mouse_on"], false);
    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"set_overlay","on":false}"#);
    assert_eq!(v["overlay_on"], false);

    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"detect_layout"}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["matched"], Value::Null);

    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"select_region","idx":0}"#);
    assert_eq!(v["region_idx"], 0);
    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"switch_layout","idx":1}"#);
    assert_eq!(v["layout_name"], "Stash");

    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"save_profile"}"#);
    assert_eq!(v["ok"], true);
    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"list_profiles"}"#);
    assert_eq!(v["profiles"], json!(["default"]));
    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"load_profile","name":"default"}"#);
    assert_eq!(v["ok"], true);
    let (v, _) = call(&mut rpc_eng, r#"{"cmd":"export_json"}"#);
    assert_eq!(v["profile"]["layouts"].as_array().unwrap().len(), 2);

    let (v, q) = call(&mut rpc_eng, r#"{"cmd":"quit","id":"bye"}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["id"], "bye");
    assert!(q);
}

// ---------------------------------------------------------------------------
// Boundary (a): Normalization, zero cols/rows, inverted/<8px rects, bad cell_w/h
// ---------------------------------------------------------------------------

#[test]
fn boundary_a_normalization_zero_grids_inverted_rects_and_bad_cell_sizes() {
    // Empty layouts and empty regions normalize to safe non-empty defaults.
    let p_empty: ProfileConfig = serde_json::from_str(r#"{"layouts":[]}"#).unwrap();
    let p_norm = p_empty.normalized();
    assert_eq!(p_norm.layouts.len(), 1);
    assert_eq!(p_norm.layouts[0].regions.len(), 1);

    let l_empty: Layout = serde_json::from_str(r#"{"name":"Empty","regions":[]}"#).unwrap();
    let l_norm = l_empty.normalized();
    assert_eq!(l_norm.regions.len(), 1);
    assert_eq!(l_norm.regions[0].name, "区域1");

    // 0 cols / 0 rows clamped to 1x1 in compute_region and auto_fill_cell_size.
    let mut zero_reg = Region {
        rx1: 10.0,
        ry1: 20.0,
        rx2: 110.0,
        ry2: 80.0,
        cols: 0,
        rows: 0,
        cell_w: String::new(),
        cell_h: String::new(),
        origin: "center".into(),
        ..Default::default()
    };
    let g = compute_region(&zero_reg);
    assert_eq!((g.cols, g.rows), (1, 1));
    assert_eq!((g.cell_w, g.cell_h), (100.0, 60.0));
    assert_eq!(g.points, vec![[60.0, 50.0]]);
    zero_reg.auto_fill_cell_size();
    assert_eq!((zero_reg.cell_w.as_str(), zero_reg.cell_h.as_str()), ("100", "60"));

    // Inverted rects and <8px rects are swapped, expanded to >=8px, and clamped to image bounds.
    let mut inv = Region {
        rx1: 105.0,
        ry1: 53.0,
        rx2: 102.0,
        ry2: 50.0,
        ..Default::default()
    };
    inv.normalize_rect(None);
    assert_eq!(inv.rect(), (102.0, 50.0, 110.0, 58.0));

    let mut oob = Region {
        rx1: -50.0,
        ry1: -20.0,
        rx2: 500.0,
        ry2: 400.0,
        ..Default::default()
    };
    oob.normalize_rect(Some((200, 150)));
    assert_eq!(oob.rect(), (0.0, 0.0, 200.0, 150.0));

    let mut far_edge = Region {
        rx1: 199.0,
        ry1: 149.0,
        rx2: 205.0,
        ry2: 155.0,
        ..Default::default()
    };
    far_edge.normalize_rect(Some((200, 150)));
    assert_eq!(far_edge.rect(), (192.0, 142.0, 200.0, 150.0));

    // Non-positive, NaN, Inf, and non-numeric cell_w/cell_h fall back to box / count.
    for bad in ["", "   ", "0", "-0", "-12.5", "NaN", "inf", "-inf", "abc"] {
        assert_eq!(parse_pos_float(bad), None, "parse_pos_float({bad:?})");
        let reg = Region {
            rx1: 0.0,
            ry1: 0.0,
            rx2: 100.0,
            ry2: 80.0,
            cols: 4,
            rows: 2,
            cell_w: bad.to_string(),
            cell_h: bad.to_string(),
            ..Default::default()
        };
        let res = compute_region(&reg);
        assert_eq!((res.cell_w, res.cell_h), (25.0, 40.0));
    }

    // Invalid / non-positive Layout target_resolution values clamp or fall back safely.
    let bad_res = Layout {
        res_w: "not_a_num".into(),
        res_h: "-50".into(),
        ..Default::default()
    };
    assert_eq!(bad_res.target_resolution(), (1920, 1));
    let float_res = Layout {
        res_w: " 1920.9 ".into(),
        res_h: "0".into(),
        ..Default::default()
    };
    assert_eq!(float_res.target_resolution(), (1920, 1));
}

// ---------------------------------------------------------------------------
// Boundary (b): Corrupt JSON files, missing profiles, invalid config names
// ---------------------------------------------------------------------------

#[test]
fn boundary_b_corrupt_files_missing_profiles_and_invalid_names() {
    let dir = TempDirGuard::new("boundary_b");

    // Corrupt active_config.json variants fall back to "default".
    for bad in ["{broken", "123", "[]", "{}"] {
        std::fs::write(config::active_config_file(dir.path()), bad).unwrap();
        assert_eq!(config::read_active_config_name(dir.path()), "default");
    }

    // Corrupt configs/default.json returns Err from load_profile, safe default from load_active_profile.
    std::fs::create_dir_all(config::configs_dir(dir.path())).unwrap();
    std::fs::write(config::config_path(dir.path(), "default"), "{ invalid json").unwrap();
    assert!(config::load_profile(dir.path(), "default").is_err());

    let (active, prof) = config::load_active_profile(dir.path());
    assert_eq!(active, "default");
    assert_eq!(prof, ProfileConfig::default());

    // Missing profile fails cleanly without mutating existing engine state.
    assert!(config::load_profile(dir.path(), "missing_game").is_err());
    let mut eng = BagbuddyEngine::from_json(&two_layout_profile_json()).unwrap();
    assert!(eng.load_profile("missing_game").is_err());
    assert_eq!(eng.layouts().len(), 2);
    assert_eq!(eng.current_layout().name, "MainBag");

    // ui_lang.json edge cases and corrupt JSON.
    assert_eq!(load_ui_lang(dir.path()), UiLang::Zh);
    std::fs::write(dir.path().join("ui_lang.json"), "{bad").unwrap();
    assert_eq!(load_ui_lang(dir.path()), UiLang::Zh);
    std::fs::write(dir.path().join("ui_lang.json"), r#"{"lang":" EN "}"#).unwrap();
    assert_eq!(load_ui_lang(dir.path()), UiLang::En);
    std::fs::write(dir.path().join("ui_lang.json"), r#"{"lang":"fr"}"#).unwrap();
    assert_eq!(load_ui_lang(dir.path()), UiLang::Zh);
    save_ui_lang(dir.path(), UiLang::En);
    assert_eq!(load_ui_lang(dir.path()), UiLang::En);

    // Invalid config names with forbidden filesystem characters, dots, and whitespace.
    assert_eq!(
        config::safe_config_name(r#"a\b/c:d*e?f"g<h>i|j"#),
        "a_b_c_d_e_f_g_h_i_j"
    );
    assert_eq!(config::safe_config_name("..my.profile.. "), "my.profile");
    assert_eq!(config::safe_config_name("..."), "default");
    assert_eq!(config::safe_config_name(" . . "), "default");
    assert_eq!(config::safe_config_name("   \t\n  "), "default");
}

// ---------------------------------------------------------------------------
// Boundary (c): OOB indices, self-link, and last-item deletion guards
// ---------------------------------------------------------------------------

#[test]
fn boundary_c_oob_indices_self_link_and_last_item_guards() {
    let mut eng = BagbuddyEngine::from_json(&two_layout_profile_json()).unwrap();
    eng.set_cross_region(false);

    // Out-of-bounds SDK indices return false / None without corrupting state.
    assert!(!eng.switch_layout(99));
    assert_eq!(eng.current_layout_index(), 0);
    assert!(!eng.select_region(99));
    assert_eq!(eng.current_region_index(), 0);
    assert!(!eng.clear_region_links(99));
    assert_eq!(eng.link_regions(0, 99), None);
    assert_eq!(eng.link_regions(99, 0), None);

    // Self-link is rejected and must not flip cross_region on.
    assert_eq!(eng.link_regions(0, 0), None);
    assert!(!eng.is_cross_region());

    let mut regs = vec![make_region("Only", (0.0, 0.0, 100.0, 100.0), 2, 2, "center")];
    assert_eq!(link_regions_auto(&mut regs, 0, 0), None);
    assert!(!regs[0].has_any_link());

    // step_navigation handles empty slices, OOB cur, and OOB cell_index safely.
    assert_eq!(step_navigation(&[], 0, 0, true, 1, 0), StepOutcome::Empty);
    assert_eq!(step_navigation(&regs, 5, 0, true, 1, 0), StepOutcome::Empty);
    assert_eq!(
        step_navigation(&regs, 0, 100, false, 1, 0),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 1,
            switched_region: false,
        }
    );

    // Out-of-bounds indices in FFI.
    let json_c = CString::new(two_layout_profile_json()).unwrap();
    unsafe {
        let h = bagbuddy_create_from_json(json_c.as_ptr());
        assert!(!h.is_null());
        assert_eq!(bagbuddy_switch_layout(h, 99), 0);
        assert_eq!(bagbuddy_current_layout(h), 0);
        assert_eq!(bagbuddy_select_region(h, 99), 0);
        assert_eq!(bagbuddy_current_region(h), 0);
        bagbuddy_destroy(h);
    }

    // Out-of-bounds and negative indices in JSON-RPC.
    for req in [
        r#"{"cmd":"switch_layout","idx":99}"#,
        r#"{"cmd":"switch_layout","idx":-1}"#,
        r#"{"cmd":"select_region","idx":99}"#,
        r#"{"cmd":"select_region","idx":-2}"#,
    ] {
        let (raw, quit) = handle_rpc_line(&mut eng, req);
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["ok"], false, "expected error for {req}");
        assert!(!quit);
    }

    // Last-item invariants: normalizing empty structures & deleting the last profile file.
    let eng_empty = BagbuddyEngine::from_json(r#"{"layouts":[{"name":"L","regions":[]}]}"#).unwrap();
    assert_eq!(eng_empty.layouts().len(), 1);
    assert_eq!(eng_empty.regions().len(), 1);
    fix_region_links(&mut [], Some(0));

    let dir = TempDirGuard::new("boundary_c_last");
    let _ = config::load_active_profile(dir.path());
    config::delete_profile(dir.path(), "default").unwrap();
    assert_eq!(config::list_config_names(dir.path()), vec!["default"]);
    let (recovered_name, recovered_prof) = config::load_active_profile(dir.path());
    assert_eq!(recovered_name, "default");
    assert!(!recovered_prof.layouts.is_empty());
    assert!(!recovered_prof.layouts[0].regions.is_empty());
}

// ---------------------------------------------------------------------------
// Boundary (d): FFI null pointers & invalid UTF-8 inputs
// ---------------------------------------------------------------------------

#[test]
fn boundary_d_ffi_null_pointers_and_invalid_utf8() {
    let invalid_utf8: [u8; 3] = [0xFF, 0xFE, 0x00];
    let bad_utf8_ptr = invalid_utf8.as_ptr() as *const c_char;

    unsafe {
        // Null pointers on all handle-taking and string-taking FFI functions must not panic.
        assert!(bagbuddy_create_from_json(ptr::null()).is_null());
        assert!(bagbuddy_create_from_json(bad_utf8_ptr).is_null());
        let empty_c = CString::new("").unwrap();
        assert!(bagbuddy_create_from_json(empty_c.as_ptr()).is_null());
        let bad_json_c = CString::new("{not valid json").unwrap();
        assert!(bagbuddy_create_from_json(bad_json_c.as_ptr()).is_null());

        bagbuddy_destroy(ptr::null_mut());
        bagbuddy_free_string(ptr::null_mut());
        assert_eq!(bagbuddy_load_profile(ptr::null_mut(), ptr::null()), 0);
        assert_eq!(bagbuddy_load_profile(ptr::null_mut(), bad_utf8_ptr), 0);
        assert_eq!(bagbuddy_save_profile(ptr::null_mut()), 0);
        assert!(bagbuddy_export_json(ptr::null()).is_null());
        assert_eq!(bagbuddy_layout_count(ptr::null()), 0);
        assert_eq!(bagbuddy_current_layout(ptr::null()), 0);
        assert_eq!(bagbuddy_switch_layout(ptr::null_mut(), 0), 0);
        assert_eq!(bagbuddy_region_count(ptr::null()), 0);
        assert_eq!(bagbuddy_current_region(ptr::null()), 0);
        assert_eq!(bagbuddy_select_region(ptr::null_mut(), 0), 0);
        bagbuddy_set_image_size(ptr::null_mut(), 1920, 1080);
        bagbuddy_set_cross_region(ptr::null_mut(), 1);
        bagbuddy_set_mouse_active(ptr::null_mut(), 0);
        bagbuddy_set_overlay(ptr::null_mut(), 0);

        let step = bagbuddy_step(ptr::null_mut(), 1, 0);
        assert_eq!(step.status, BAGBUDDY_STEP_EMPTY);
        assert_eq!((step.region_idx, step.cell_index, step.screen_x, step.screen_y), (0, 0, 0, 0));

        let mv = bagbuddy_move_to_current(ptr::null_mut());
        assert_eq!((mv.valid, mv.x, mv.y), (0, 0, 0));
        let pt = bagbuddy_get_current_point(ptr::null());
        assert_eq!((pt.valid, pt.x, pt.y), (0, 0, 0));
        assert_eq!(bagbuddy_detect_layout(ptr::null_mut()), -1);

        // Valid handle with null / invalid UTF-8 profile name must return 0 without panicking.
        let json_c = CString::new(two_layout_profile_json()).unwrap();
        let h = bagbuddy_create_from_json(json_c.as_ptr());
        assert!(!h.is_null());
        assert_eq!(bagbuddy_load_profile(h, ptr::null()), 0);
        assert_eq!(bagbuddy_load_profile(h, bad_utf8_ptr), 0);
        bagbuddy_destroy(h);
    }
}

// ---------------------------------------------------------------------------
// Boundary (e): JSON-RPC malformed inputs, missing/unknown cmd, bad param types
// ---------------------------------------------------------------------------

#[test]
fn boundary_e_json_rpc_malformed_and_invalid_params() {
    let mut eng = BagbuddyEngine::from_json(&two_layout_profile_json()).unwrap();

    let call = |eng: &mut BagbuddyEngine, req: &str| -> (Value, bool) {
        let (raw, quit) = handle_rpc_line(eng, req);
        (serde_json::from_str(&raw).unwrap(), quit)
    };

    for bad_req in [
        "",
        "   \t\r\n  ",
        "{broken json",
        "[1, 2, 3]",
        "\"just a string\"",
        "42",
        r#"{"id":7}"#,
        r#"{"cmd":123,"id":8}"#,
        r#"{"cmd":"nonexistent_cmd","id":9}"#,
        r#"{"cmd":"switch_layout"}"#,
        r#"{"cmd":"switch_layout","idx":"0"}"#,
        r#"{"cmd":"select_region","idx":null}"#,
        r#"{"cmd":"load_profile"}"#,
        r#"{"cmd":"load_profile","name":123}"#,
        r#"{"cmd":"set_mouse","on":"true"}"#,
        r#"{"cmd":"set_overlay","on":1}"#,
        r#"{"cmd":"set_cross_region","on":null}"#,
    ] {
        let (v, quit) = call(&mut eng, bad_req);
        assert_eq!(v["ok"], false, "expected ok=false for {bad_req}");
        assert!(!quit, "error should never quit for {bad_req}");
    }

    // Verify id is still echoed on missing/unknown cmd errors.
    let (v, _) = call(&mut eng, r#"{"id":"err-1"}"#);
    assert_eq!(v["id"], "err-1");
    let (v, _) = call(&mut eng, r#"{"cmd":"nope","id":"err-2"}"#);
    assert_eq!(v["id"], "err-2");

    // Non-integer dcol/drow in step fall back safely to (0, 0) without failing.
    let (v, quit) = call(&mut eng, r#"{"cmd":"step","dcol":"bad","drow":true}"#);
    assert!(!quit);
    assert_eq!(v["ok"], true);
    assert_eq!(v["region_idx"], 0);
    assert_eq!(v["cell_index"], 0);
}

// ---------------------------------------------------------------------------
// Boundary (f): Legacy layouts.json migration guards
// ---------------------------------------------------------------------------

#[test]
fn boundary_f_legacy_layouts_migration_guards() {
    // Case 1: Empty configs/ + object-format layouts.json -> migrates to configs/default.json.
    let dir_obj = TempDirGuard::new("boundary_f_obj");
    std::fs::write(
        config::legacy_layouts_file(dir_obj.path()),
        r#"{
            "layouts": [{"name": "LegacyObjBag", "res_w": "2560", "res_h": "1440", "regions": []}],
            "hotkeys": {"toggle_mouse": "F11"},
            "cross_region": true
        }"#,
    )
    .unwrap();

    let (active, prof) = config::load_active_profile(dir_obj.path());
    assert_eq!(active, "default");
    assert_eq!(prof.layouts[0].name, "LegacyObjBag");
    assert_eq!(prof.layouts[0].res_w, "2560");
    assert_eq!(prof.layouts[0].regions.len(), 1);
    assert_eq!(prof.hotkeys.get("toggle_mouse").map(String::as_str), Some("f11"));
    assert!(prof.cross_region);
    assert!(config::config_path(dir_obj.path(), "default").is_file());

    // Case 2: Empty configs/ + early array-format layouts.json + legacy hotkeys.json.
    let dir_arr = TempDirGuard::new("boundary_f_arr");
    std::fs::write(
        config::legacy_layouts_file(dir_arr.path()),
        r#"[{"name": "LegacyArrayBag", "res_w": "1280", "res_h": "720", "regions": []}]"#,
    )
    .unwrap();
    std::fs::write(
        config::legacy_hotkeys_file(dir_arr.path()),
        r#"{"toggle_overlay": "F8"}"#,
    )
    .unwrap();

    let (active_arr, prof_arr) = config::load_active_profile(dir_arr.path());
    assert_eq!(active_arr, "default");
    assert_eq!(prof_arr.layouts[0].name, "LegacyArrayBag");
    assert_eq!(prof_arr.layouts[0].target_resolution(), (1280, 720));
    assert_eq!(prof_arr.hotkeys.get("toggle_overlay").map(String::as_str), Some("f8"));

    // Case 3: configs/ already has a .json file -> migration MUST NOT run or overwrite anything.
    let dir_existing = TempDirGuard::new("boundary_f_existing");
    let mut existing_prof = ProfileConfig::default();
    existing_prof.layouts[0].name = "KeepMeIntact".to_string();
    config::save_profile(dir_existing.path(), "existing", &existing_prof).unwrap();
    let existing_before =
        std::fs::read_to_string(config::config_path(dir_existing.path(), "existing")).unwrap();

    std::fs::write(
        config::legacy_layouts_file(dir_existing.path()),
        r#"{"layouts":[{"name":"ShouldNotMigrate","regions":[]}]}"#,
    )
    .unwrap();

    config::ensure_configs_migrated(dir_existing.path());
    assert!(!config::config_path(dir_existing.path(), "default").exists());
    let existing_after =
        std::fs::read_to_string(config::config_path(dir_existing.path(), "existing")).unwrap();
    assert_eq!(existing_before, existing_after);

    let (active_ex, prof_ex) = config::load_active_profile(dir_existing.path());
    assert_eq!(active_ex, "existing");
    assert_eq!(prof_ex.layouts[0].name, "KeepMeIntact");
    assert!(!config::config_path(dir_existing.path(), "default").exists());
}
