// 引入无头核心引擎与事件回调 trait。
use controller_bagbuddy::api::{BagbuddyCallbacks, BagbuddyEngine};
// 引入 JSON-RPC 单行命令处理器。
use controller_bagbuddy::cli::handle_rpc_line;
// 引入配置文件读写与名称清洗模块。
use controller_bagbuddy::config;
// 引入全部 C ABI / FFI 导出函数与步进/轨迹常量。
use controller_bagbuddy::ffi::{
    bagbuddy_create, bagbuddy_create_from_json, bagbuddy_current_layout, bagbuddy_current_region,
    bagbuddy_destroy, bagbuddy_detect_layout, bagbuddy_export_json, bagbuddy_free_string,
    bagbuddy_get_current_point, bagbuddy_get_landing_jitter, bagbuddy_get_trajectory_mode,
    bagbuddy_layout_count, bagbuddy_load_profile, bagbuddy_move_to_current, bagbuddy_region_count,
    bagbuddy_save_profile, bagbuddy_select_region, bagbuddy_set_cross_region,
    bagbuddy_set_image_size, bagbuddy_set_landing_jitter, bagbuddy_set_motion_params,
    bagbuddy_set_mouse_active, bagbuddy_set_overlay, bagbuddy_set_trajectory_mode, bagbuddy_step,
    bagbuddy_switch_layout, bagbuddy_version, BAGBUDDY_STEP_BLOCKED, BAGBUDDY_STEP_EMPTY,
    BAGBUDDY_STEP_MOVED, BAGBUDDY_STEP_SWITCHED_REGION, BAGBUDDY_TRAJECTORY_HUMAN_FAST,
    BAGBUDDY_TRAJECTORY_HUMAN_NATURAL, BAGBUDDY_TRAJECTORY_LINEAR_FAST,
};
// 引入国际化双语翻译与语言持久化接口。
use controller_bagbuddy::i18n::{load_ui_lang, save_ui_lang, tr_en, tr_zh, UiLang, ALL_I18N_KEYS};
// 引入键位归一化、虚拟键码映射与旧热键迁移工具。
use controller_bagbuddy::keys::{
    default_hotkeys, effective_key, norm_keysym, normalize_loaded_hotkeys, pretty_key, vk_of,
};
// 引入核心网格计算、跨区链接、分辨率预设与导航模型类型。
use controller_bagbuddy::model::{
    clear_region_links, compute_region, direction_by_centers, fix_region_links, link_regions_auto,
    preset_name_for, step_navigation, Direction, FeaturePoint, Layout, ProfileConfig, Region,
    StepOutcome,
};
// 引入多档拟人鼠标轨迹规划器、随机源与配置类型。
use controller_bagbuddy::trajectory::{
    plan_trajectory, sample_landing_point, MouseMotionConfig, MouseTrajectoryMode, TrajectoryRng,
};
// 引入 serde_json 用于校验 JSON-RPC 响应结构。
use serde_json::Value;
// 引入有序字典用于构造旧热键测试样本。
use std::collections::BTreeMap;
// 引入 C 字符串互转类型用于测试 C ABI FFI 接口。
use std::ffi::{CStr, CString};
// 引入路径类型构造临时测试目录。
use std::path::PathBuf;
// 引入空指针模块验证 FFI 空指针安全性。
use std::ptr;
// 引入线程安全共享引用与互斥锁用于记录 SDK 事件回调。
use std::sync::{Arc, Mutex};
// 引入系统时间戳以生成唯一临时目录名。
use std::time::{SystemTime, UNIX_EPOCH};

// 创建一个带时间戳后缀的独立临时目录，避免并发测试互相污染磁盘状态。
fn temp_test_dir(tag: &str) -> PathBuf {
    // 获取当前时间距 Unix 纪元的纳秒数作为唯一标识。
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // 拼接位于系统临时目录下的专属测试文件夹路径。
    let dir = std::env::temp_dir().join(format!("bagbuddy_test_{tag}_{nanos}"));
    // 递归创建测试目录。
    std::fs::create_dir_all(&dir).unwrap();
    // 返回创建好的目录路径。
    dir
}

// 构造一份包含双大区与双向跨区链接的标准测试 JSON 字符串。
fn sample_two_region_json() -> String {
    // 使用原始字符串字面量编写结构清晰的 ProfileConfig JSON。
    r#"{
        "layouts": [
            {
                "name": "主背包",
                "switch_key": "d",
                "res_w": "1920",
                "res_h": "1080",
                "feature_points": [],
                "regions": [
                    {
                        "name": "左区",
                        "rx1": 0, "ry1": 0, "rx2": 100, "ry2": 100,
                        "cols": 2, "rows": 2,
                        "cell_w": "50", "cell_h": "50",
                        "origin": "center",
                        "locked": false,
                        "link_left": null, "link_right": 1,
                        "link_up": null, "link_down": null
                    },
                    {
                        "name": "右区",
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
                "name": "仓库",
                "switch_key": "s",
                "res_w": "1920",
                "res_h": "1080",
                "feature_points": [],
                "regions": [
                    {
                        "name": "仓库格",
                        "rx1": 10, "ry1": 10, "rx2": 110, "ry2": 110,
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

// 测试 1：校验全部国际化词条在中英文词典中一一对应、无缺漏。
#[test]
fn i18n_complete_parity_between_zh_and_en() {
    // 遍历所有已登记的国际化键名。
    for &key in ALL_I18N_KEYS {
        // 断言中文词典中存在该词条。
        assert!(tr_zh(key).is_some(), "Missing zh translation for key: {key}");
        // 断言英文词典中存在该词条。
        assert!(tr_en(key).is_some(), "Missing en translation for key: {key}");
    }
}

// 测试 2：校验界面语言默认值为中文、读写往返一致以及非法 JSON 自动回退。
#[test]
fn ui_lang_roundtrip_and_default() {
    // 创建独立临时目录。
    let dir = temp_test_dir("lang");
    // 文件不存在时应默认返回中文。
    assert_eq!(load_ui_lang(&dir), UiLang::Zh);
    // 写入英文配置后再次读取应得到英文。
    save_ui_lang(&dir, UiLang::En);
    assert_eq!(load_ui_lang(&dir), UiLang::En);
    // 切换回中文并校验落盘结果。
    save_ui_lang(&dir, UiLang::Zh);
    assert_eq!(load_ui_lang(&dir), UiLang::Zh);
    // 写入损坏 JSON 文本后读取应安全回退为中文。
    std::fs::write(dir.join("ui_lang.json"), "{ invalid json").unwrap();
    assert_eq!(load_ui_lang(&dir), UiLang::Zh);
    // 清理临时测试目录。
    let _ = std::fs::remove_dir_all(dir);
}

// 测试 3：校验大区格子坐标在「格子中心」与「左上角」两种原点模式下的计算结果。
#[test]
fn compute_region_center_and_topleft() {
    // 构造 200x100、4 列 2 行、中心原点的测试大区。
    let reg = Region {
        rx1: 100.0,
        ry1: 200.0,
        rx2: 300.0,
        ry2: 300.0,
        cols: 4,
        rows: 2,
        cell_w: String::new(),
        cell_h: String::new(),
        origin: "center".to_string(),
        ..Default::default()
    };
    // 计算格子点阵并校验行列、单格宽高及首尾格坐标。
    let res = compute_region(&reg);
    assert_eq!(res.cols, 4);
    assert_eq!(res.rows, 2);
    assert_eq!(res.cell_w, 50.0);
    assert_eq!(res.cell_h, 50.0);
    assert_eq!(res.points.len(), 8);
    assert_eq!(res.points[0], [125.0, 225.0]);
    assert_eq!(res.points[7], [275.0, 275.0]);

    // 克隆大区并切换为左上角原点模式，重新验证首尾格坐标。
    let mut tl = reg.clone();
    tl.origin = "topleft".to_string();
    let res_tl = compute_region(&tl);
    assert_eq!(res_tl.points[0], [100.0, 200.0]);
    assert_eq!(res_tl.points[7], [250.0, 250.0]);
}

// 测试 4：校验仓库自带的 configs/default.json 与 configs/2.json 可无损加载。
#[test]
fn repo_configs_load_without_data_loss() {
    // 获取当前 Cargo 工程根目录路径。
    let repo_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // 加载 default.json 并校验多界面、切换键、跨区链接与特征点完整保留。
    let p_default = config::load_profile(&repo_dir, "default").expect("load default.json");
    assert_eq!(p_default.layouts.len(), 2);
    assert_eq!(p_default.layouts[0].name, "背包");
    assert_eq!(p_default.layouts[0].switch_key, "d");
    assert_eq!(p_default.layouts[0].regions.len(), 3);
    assert_eq!(p_default.layouts[0].regions[0].link_right, Some(1));
    assert_eq!(p_default.layouts[0].regions[0].link_up, Some(2));
    assert_eq!(p_default.layouts[0].feature_points.len(), 3);
    assert!(p_default.cross_region);

    // 加载 2.json 并校验其分辨率与跨区开关字段。
    let p_two = config::load_profile(&repo_dir, "2").expect("load 2.json");
    assert_eq!(p_two.layouts.len(), 1);
    assert_eq!(p_two.layouts[0].res_w, "1280");
    assert_eq!(p_two.layouts[0].res_h, "960");
    assert!(!p_two.cross_region);
}

// 测试 5：校验跨区双向链接建立、边缘跨区跳转、无链接阻挡、区内环绕与清除链接逻辑。
#[test]
fn cross_region_navigation_and_wrapping() {
    // 构造左右排布的两个测试大区。
    let mut regions = vec![
        Region {
            name: "left_bag".into(),
            rx1: 0.0,
            ry1: 0.0,
            rx2: 100.0,
            ry2: 100.0,
            cols: 2,
            rows: 2,
            cell_w: "50".into(),
            cell_h: "50".into(),
            ..Default::default()
        },
        Region {
            name: "right_bag".into(),
            rx1: 200.0,
            ry1: 0.0,
            rx2: 350.0,
            ry2: 100.0,
            cols: 3,
            rows: 2,
            cell_w: "50".into(),
            cell_h: "50".into(),
            ..Default::default()
        },
    ];

    // 按几何中心比较，右区位于左区的右侧。
    assert_eq!(
        direction_by_centers(&regions[0], &regions[1]),
        Direction::Right
    );
    // 建立自动双向链接并验证双边指针。
    let linked = link_regions_auto(&mut regions, 0, 1);
    assert_eq!(linked, Some((Direction::Right, None)));
    assert_eq!(regions[0].link_right, Some(1));
    assert_eq!(regions[1].link_left, Some(0));

    // 开启跨区时从左区第 1 行第 1 列（索引 3）向右一步，应跳到右区第 1 行第 0 列（索引 3）。
    let out = step_navigation(&regions, 0, 3, true, 1, 0);
    assert_eq!(
        out,
        StepOutcome::Moved {
            region_idx: 1,
            cell_index: 3,
            switched_region: true
        }
    );

    // 开启跨区时向左走且无左向链接，应停留在边缘返回 BlockedAtEdge。
    assert_eq!(
        step_navigation(&regions, 0, 0, true, -1, 0),
        StepOutcome::BlockedAtEdge
    );

    // 关闭跨区时向左走应在本大区同行内环绕到最右格（索引 1）。
    assert_eq!(
        step_navigation(&regions, 0, 0, false, -1, 0),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 1,
            switched_region: false
        }
    );

    // 清除大区 0 的链接后，双方互指的链接都应被清空。
    clear_region_links(&mut regions, 0);
    assert_eq!(regions[0].link_right, None);
    assert_eq!(regions[1].link_left, None);
}

// 测试 6：校验删除中间大区后，剩余大区的跨区链接索引能够正确重排。
#[test]
fn fix_region_links_reindexes_after_delete() {
    // 构造 3 个大区并设置跨越中间大区 1 的链接关系。
    let mut regions = vec![Region::default(), Region::default(), Region::default()];
    regions[0].link_right = Some(2);
    regions[2].link_left = Some(0);
    regions[0].link_down = Some(1);
    // 移除索引 1 的大区并调用重排函数。
    regions.remove(1);
    fix_region_links(&mut regions, Some(1));
    // 原指向 2 的链接应前移为 1，原指向被删大区 1 的链接应清空为 None。
    assert_eq!(regions[0].link_right, Some(1));
    assert_eq!(regions[0].link_down, None);
    assert_eq!(regions[1].link_left, Some(0));
}

// 测试 7：校验键名归一化、Windows 虚拟键码映射、可读展示与旧版 region_* 热键迁移。
#[test]
fn keysym_vk_and_legacy_hotkey_migration() {
    // 验证小键盘键名归一化、虚拟键码及美化显示。
    assert_eq!(norm_keysym("KP_Left"), "left");
    assert_eq!(vk_of("left"), 0x25);
    assert_eq!(vk_of("prior"), 0x21);
    assert_eq!(vk_of("f10"), 0x79);
    assert_eq!(vk_of("numpad5"), 0x65);
    assert_eq!(pretty_key("prior"), "PageUp");
    assert_eq!(pretty_key("left"), "←");
    assert_eq!(pretty_key("f10"), "F10");

    // 构造含旧字段 region_left/region_right 且 cell_left 为空的旧热键表。
    let mut legacy = BTreeMap::new();
    legacy.insert("region_left".to_string(), "a".to_string());
    legacy.insert("region_right".to_string(), "d".to_string());
    legacy.insert("cell_left".to_string(), String::new());
    // 归一化后应将 region_left 迁移至 cell_left 并清空废弃键。
    let norm = normalize_loaded_hotkeys(Some(&legacy));
    assert_eq!(norm.get("cell_left").map(|s| s.as_str()), Some("a"));
    assert_eq!(norm.get("region_left").map(|s| s.as_str()), Some(""));
    // 校验默认热键表中的上方向键。
    assert_eq!(effective_key(&default_hotkeys(), "cell_up"), "up");
}

// 测试 8：校验配置文件名非法字符清洗及旧根目录 layouts.json 自动迁移流程。
#[test]
fn legacy_layouts_migration_and_config_sanitization() {
    // 校验非法路径字符替换为下划线，空白名回退为 default。
    assert_eq!(config::safe_config_name("my:game/1*?. "), "my_game_1__");
    assert_eq!(config::safe_config_name("   "), "default");

    // 创建仅含旧版 layouts.json 的临时目录。
    let dir = temp_test_dir("migrate");
    let legacy_json = r#"{
        "layouts": [{ "name": "旧背包", "res_w": "2560", "res_h": "1440", "regions": [] }],
        "cross_region": true
    }"#;
    std::fs::write(dir.join("layouts.json"), legacy_json).unwrap();

    // 加载活动配置应自动迁移生成 configs/default.json 并完整保留字段。
    let (active, prof) = config::load_active_profile(&dir);
    assert_eq!(active, "default");
    assert_eq!(prof.layouts[0].name, "旧背包");
    assert_eq!(prof.layouts[0].res_w, "2560");
    assert!(prof.cross_region);
    assert!(dir.join("configs").join("default.json").is_file());

    // 清理临时测试目录。
    let _ = std::fs::remove_dir_all(dir);
}

// 测试 9：校验特征点 RGB 容差判定、分辨率预设识别、图像到屏幕缩放映射及链接自动开启跨区。
#[test]
fn feature_point_tolerance_and_presets() {
    // 构造容差为 15 的特征点，验证临界值内匹配成功、超界 1 失败。
    let fp = FeaturePoint {
        x: 100.0,
        y: 200.0,
        r: 100,
        g: 150,
        b: 200,
        tol: 15,
    };
    assert!(fp.matches_rgb((115, 135, 215)));
    assert!(!fp.matches_rgb((116, 150, 200)));

    // 校验常见分辨率预设名与自定义回退名。
    assert_eq!(preset_name_for(1920, 1080), "1K / 1080p (1920×1080)");
    assert_eq!(preset_name_for(1280, 960), "自定义");

    // 校验 1920x1080 截图中心映射到 2560x1440 目标屏幕坐标。
    let lay = Layout {
        res_w: "2560".into(),
        res_h: "1440".into(),
        ..Default::default()
    };
    assert_eq!(
        lay.image_to_screen(960.0, 540.0, Some((1920, 1080))),
        (1280, 720)
    );

    // 若已加载配置包含跨区链接，归一化时应自动开启 cross_region。
    let reg0 = Region {
        link_right: Some(1),
        ..Default::default()
    };
    let prof = ProfileConfig {
        layouts: vec![Layout {
            regions: vec![reg0, Region::default()],
            ..Default::default()
        }],
        hotkeys: default_hotkeys(),
        cross_region: false,
        ..Default::default()
    }
    .normalized();
    assert!(prof.cross_region);
}

// 用于测试 BagbuddyCallbacks 的事件记录器结构体。
#[derive(Default)]
struct RecordingCallbacks {
    // 记录界面切换事件：(界面索引, 界面名称)。
    layout_switches: Mutex<Vec<(usize, String)>>,
    // 记录大区选中事件：(大区索引, 大区名称)。
    region_selects: Mutex<Vec<(usize, String)>>,
    // 记录格子移动事件：(大区索引, 格子索引, 屏幕X, 屏幕Y)。
    cell_moves: Mutex<Vec<(usize, usize, i32, i32)>>,
    // 记录状态提示文本历史。
    statuses: Mutex<Vec<String>>,
}

// 为 RecordingCallbacks 实现 BagbuddyCallbacks 事件回调 trait。
impl BagbuddyCallbacks for RecordingCallbacks {
    // 捕获界面切换事件。
    fn on_layout_switched(&self, layout_idx: usize, layout_name: &str) {
        self.layout_switches
            .lock()
            .unwrap()
            .push((layout_idx, layout_name.to_string()));
    }

    // 捕获大区选中事件。
    fn on_region_selected(&self, region_idx: usize, region_name: &str) {
        self.region_selects
            .lock()
            .unwrap()
            .push((region_idx, region_name.to_string()));
    }

    // 捕获格子移动及映射坐标事件。
    fn on_cell_moved(&self, region_idx: usize, cell_index: usize, screen_x: i32, screen_y: i32) {
        self.cell_moves
            .lock()
            .unwrap()
            .push((region_idx, cell_index, screen_x, screen_y));
    }

    // 捕获引擎状态提示事件。
    fn on_status(&self, message: &str) {
        self.statuses.lock().unwrap().push(message.to_string());
    }
}

// 测试 10：全面验证 BagbuddyEngine Rust SDK 的加载/保存/切换/步进/链接/导出与回调通知。
#[test]
fn sdk_engine_lifecycle_navigation_links_and_callbacks() {
    // 构造隔离临时目录并初始化内存与磁盘态引擎。
    let dir = temp_test_dir("sdk_engine");
    let mut engine = BagbuddyEngine::new(&dir);
    // 注册事件记录回调器。
    let hooks = Arc::new(RecordingCallbacks::default());
    engine.set_callbacks(Some(hooks.clone()));

    // 验证语言切换与持久化读取。
    engine.set_language(UiLang::En);
    assert_eq!(engine.ui_lang(), UiLang::En);
    assert_eq!(load_ui_lang(&dir), UiLang::En);

    // 验证热键更新与全局锁定开关。
    engine.set_hotkey("toggle_mouse", "F10");
    assert_eq!(
        engine.hotkeys().get("toggle_mouse").map(String::as_str),
        Some("f10")
    );
    engine.set_global_lock(false);
    assert!(!engine.is_global_lock());

    // 添加第二个界面并验证回调与切换结果。
    let extra_idx = engine.add_layout(Layout {
        name: "Shop".into(),
        res_w: "1920".into(),
        res_h: "1080".into(),
        regions: vec![Region {
            name: "LeftShop".into(),
            rx1: 0.0,
            ry1: 0.0,
            rx2: 100.0,
            ry2: 100.0,
            cols: 2,
            rows: 2,
            cell_w: "50".into(),
            cell_h: "50".into(),
            origin: "center".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    assert_eq!(extra_idx, 1);
    assert_eq!(engine.current_layout_index(), 1);
    assert_eq!(engine.current_layout().name, "Shop");

    // 在当前界面追加右侧大区并建立双向跨区链接。
    let r2_idx = engine.add_region(Region {
        name: "RightShop".into(),
        rx1: 200.0,
        ry1: 0.0,
        rx2: 300.0,
        ry2: 100.0,
        cols: 2,
        rows: 2,
        cell_w: "50".into(),
        cell_h: "50".into(),
        origin: "center".into(),
        ..Default::default()
    });
    assert_eq!(r2_idx, 1);
    assert!(engine.select_region(0));
    assert!(!engine.select_region(99));

    // 建立大区 0 与大区 1 的双向链接，应自动开启跨区移动。
    let linked = engine.link_regions(0, 1);
    assert_eq!(linked, Some((Direction::Right, None)));
    assert!(engine.is_cross_region());

    // 设置参考截图尺寸为 1920x1080，确认当前格 #0 的屏幕中心坐标为 (25, 25)。
    engine.set_image_size(Some((1920, 1080)));
    assert_eq!(engine.image_size(), Some((1920, 1080)));
    assert_eq!(engine.current_screen_point(), Some((25, 25)));

    // 向右步进 1 格到达同区第 1 格 (75, 25)。
    assert_eq!(
        engine.step(1, 0),
        StepOutcome::Moved {
            region_idx: 0,
            cell_index: 1,
            switched_region: false
        }
    );
    assert_eq!(engine.current_screen_point(), Some((75, 25)));

    // 继续向右步进 1 格应跨越到大区 1 的第 0 格 (225, 25)。
    assert_eq!(
        engine.step(1, 0),
        StepOutcome::Moved {
            region_idx: 1,
            cell_index: 0,
            switched_region: true
        }
    );
    assert_eq!(engine.current_screen_point(), Some((225, 25)));

    // 在大区 1 顶部继续向上应被边缘阻挡。
    assert_eq!(engine.step(0, -1), StepOutcome::BlockedAtEdge);

    // 清除链接后，关闭跨区即可在大区内正常环绕。
    assert!(engine.clear_region_links(0));
    assert!(!engine.clear_region_links(99));
    engine.set_cross_region(false);
    assert!(!engine.is_cross_region());

    // 保存配置并验证 list_profiles、load_profile 与 export_json/from_json 往返一致。
    engine.save_profile().expect("save_profile should succeed");
    let profiles = engine.list_profiles();
    assert!(profiles.contains(&engine.active_config().to_string()));
    let active_name = engine.active_config().to_string();
    engine
        .load_profile(&active_name)
        .expect("load_profile should succeed");
    assert_eq!(engine.layouts().len(), 2);

    // 导出 JSON 并用 from_json 重新构建新引擎核对核心数据一致。
    let exported = engine.export_json().expect("export_json should succeed");
    let cloned = BagbuddyEngine::from_json(&exported).expect("from_json should succeed");
    assert_eq!(cloned.layouts().len(), 2);
    assert_eq!(cloned.layouts()[1].name, "Shop");

    // 断言各回调队列均收到了对应的通知事件。
    assert!(!hooks.layout_switches.lock().unwrap().is_empty());
    assert!(!hooks.region_selects.lock().unwrap().is_empty());
    assert!(hooks.cell_moves.lock().unwrap().len() >= 2);
    assert!(!hooks.statuses.lock().unwrap().is_empty());

    // 清理临时测试目录。
    let _ = std::fs::remove_dir_all(dir);
}

// 测试 11：全面验证 C ABI / FFI 生命周期、导航步进、JSON 导出释放与空指针安全性。
#[test]
fn ffi_c_abi_lifecycle_step_export_and_null_safety() {
    // 校验静态版本字符串非空且与 Cargo 包版本一致。
    let ver = unsafe { CStr::from_ptr(bagbuddy_version()).to_str().unwrap() };
    assert_eq!(ver, env!("CARGO_PKG_VERSION"));

    // 验证所有 FFI 函数在传入空指针时均安全返回默认值而不崩溃。
    unsafe {
        assert!(bagbuddy_create_from_json(ptr::null()).is_null());
        let bad_json = CString::new("{ broken json").unwrap();
        assert!(bagbuddy_create_from_json(bad_json.as_ptr()).is_null());
        bagbuddy_destroy(ptr::null_mut());
        bagbuddy_free_string(ptr::null_mut());
        assert_eq!(bagbuddy_load_profile(ptr::null_mut(), ptr::null()), 0);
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
        assert_eq!(bagbuddy_step(ptr::null_mut(), 1, 0).status, BAGBUDDY_STEP_EMPTY);
        assert_eq!(bagbuddy_move_to_current(ptr::null_mut()).valid, 0);
        assert_eq!(bagbuddy_get_current_point(ptr::null()).valid, 0);
        assert_eq!(bagbuddy_detect_layout(ptr::null_mut()), -1);
    }

    // 通过内存 JSON 创建句柄并测试布局切换、大区选择、步进跨区与 JSON 导出释放。
    let sample_c = CString::new(sample_two_region_json()).unwrap();
    unsafe {
        let h = bagbuddy_create_from_json(sample_c.as_ptr());
        assert!(!h.is_null());
        assert_eq!(bagbuddy_layout_count(h), 2);
        assert_eq!(bagbuddy_current_layout(h), 0);
        assert_eq!(bagbuddy_region_count(h), 2);
        assert_eq!(bagbuddy_current_region(h), 0);

        // 设置与分辨率一致的参考截图尺寸 1920x1080。
        bagbuddy_set_image_size(h, 1920, 1080);
        let p0 = bagbuddy_get_current_point(h);
        assert_eq!(p0.valid, 1);
        assert_eq!((p0.x, p0.y), (25, 25));

        // 向右走一格进入同区第 1 格。
        let s1 = bagbuddy_step(h, 1, 0);
        assert_eq!(s1.status, BAGBUDDY_STEP_MOVED);
        assert_eq!(s1.region_idx, 0);
        assert_eq!(s1.cell_index, 1);
        assert_eq!((s1.screen_x, s1.screen_y), (75, 25));

        // 再向右走一格跨入右区第 0 格。
        let s2 = bagbuddy_step(h, 1, 0);
        assert_eq!(s2.status, BAGBUDDY_STEP_SWITCHED_REGION);
        assert_eq!(s2.region_idx, 1);
        assert_eq!(s2.cell_index, 0);
        assert_eq!((s2.screen_x, s2.screen_y), (225, 25));

        // 右区顶部向上无链接应返回阻挡状态码。
        let s3 = bagbuddy_step(h, 0, -1);
        assert_eq!(s3.status, BAGBUDDY_STEP_BLOCKED);

        // 切换大区与切换界面（含越界校验）。
        assert_eq!(bagbuddy_select_region(h, 0), 1);
        assert_eq!(bagbuddy_current_region(h), 0);
        assert_eq!(bagbuddy_select_region(h, 99), 0);
        assert_eq!(bagbuddy_switch_layout(h, 1), 1);
        assert_eq!(bagbuddy_current_layout(h), 1);
        assert_eq!(bagbuddy_switch_layout(h, 99), 0);

        // 导出 JSON 字符串验证合法性并正确释放堆内存。
        let json_ptr = bagbuddy_export_json(h);
        assert!(!json_ptr.is_null());
        let json_text = CStr::from_ptr(json_ptr).to_str().unwrap();
        let parsed: Value = serde_json::from_str(json_text).expect("exported FFI JSON valid");
        assert_eq!(parsed["layouts"].as_array().unwrap().len(), 2);
        bagbuddy_free_string(json_ptr);

        // 销毁内存态句柄。
        bagbuddy_destroy(h);
    }

    // 测试基于磁盘目录的 bagbuddy_create / bagbuddy_save_profile / bagbuddy_load_profile。
    let dir = temp_test_dir("ffi_disk");
    let dir_c = CString::new(dir.to_string_lossy().as_ref()).unwrap();
    let default_c = CString::new("default").unwrap();
    let missing_c = CString::new("does_not_exist").unwrap();
    unsafe {
        let h = bagbuddy_create(dir_c.as_ptr());
        assert!(!h.is_null());
        assert_eq!(bagbuddy_save_profile(h), 1);
        assert_eq!(bagbuddy_load_profile(h, default_c.as_ptr()), 1);
        assert_eq!(bagbuddy_load_profile(h, missing_c.as_ptr()), 0);
        assert_eq!(bagbuddy_load_profile(h, ptr::null()), 0);
        bagbuddy_destroy(h);
    }
    // 清理临时测试目录。
    let _ = std::fs::remove_dir_all(dir);
}

// 测试 12：全面验证 CLI JSON-RPC 行处理器（handle_rpc_line）的正常指令、id 透传与错误处理。
#[test]
fn cli_json_rpc_commands_id_passthrough_and_errors() {
    // 构造隔离临时目录并先保存一份两区两界面配置供 RPC 指令测试。
    let dir = temp_test_dir("rpc");
    let seed = BagbuddyEngine::from_json(&sample_two_region_json()).unwrap();
    config::save_profile(&dir, "default", &seed.profile_payload()).unwrap();
    let mut engine = BagbuddyEngine::new(&dir);

    // 辅助闭包：执行单行 JSON-RPC 并解析 JSON 响应与退出标志。
    let call = |eng: &mut BagbuddyEngine, req: &str| -> (Value, bool) {
        let (raw, quit) = handle_rpc_line(eng, req);
        let val: Value = serde_json::from_str(&raw).expect("RPC response must be valid JSON");
        (val, quit)
    };

    // 1. status 指令应返回完整快照并原样透传请求 id。
    let (v, q) = call(&mut engine, r#"{"cmd":"status","id":101}"#);
    assert!(!q);
    assert_eq!(v["ok"], true);
    assert_eq!(v["id"], 101);
    assert_eq!(v["layout_count"], 2);
    assert_eq!(v["region_count"], 2);
    assert_eq!(v["cross_region"], true);

    // 2. set_image_size 与 get_point 应返回精准坐标。
    let (v, _) = call(
        &mut engine,
        r#"{"cmd":"set_image_size","width":1920,"height":1080,"id":"sz"}"#,
    );
    assert_eq!(v["ok"], true);
    assert_eq!(v["id"], "sz");
    let (v, _) = call(&mut engine, r#"{"cmd":"get_point"}"#);
    assert_eq!(v["point"]["valid"], true);
    assert_eq!(v["point"]["x"], 25);
    assert_eq!(v["point"]["y"], 25);

    // 3. step 指令验证同区移动、跨区跳转与边缘阻挡。
    let (v, _) = call(&mut engine, r#"{"cmd":"step","dcol":1,"drow":0}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["outcome"], "moved");
    assert_eq!(v["cell_index"], 1);
    let (v, _) = call(&mut engine, r#"{"cmd":"step","dcol":1,"drow":0}"#);
    assert_eq!(v["outcome"], "switched_region");
    assert_eq!(v["switched_region"], true);
    assert_eq!(v["region_idx"], 1);
    let (v, _) = call(&mut engine, r#"{"cmd":"step","dcol":0,"drow":-1}"#);
    assert_eq!(v["outcome"], "blocked");

    // 4. set_cross_region、select_region、switch_layout、list_profiles、save/load/export_json。
    let (v, _) = call(&mut engine, r#"{"cmd":"set_cross_region","on":false}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["cross_region"], false);
    let (v, _) = call(&mut engine, r#"{"cmd":"select_region","idx":0}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["region_idx"], 0);
    let (v, _) = call(&mut engine, r#"{"cmd":"switch_layout","idx":1}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["layout_name"], "仓库");
    let (v, _) = call(&mut engine, r#"{"cmd":"save_profile"}"#);
    assert_eq!(v["ok"], true);
    let (v, _) = call(&mut engine, r#"{"cmd":"list_profiles"}"#);
    assert_eq!(v["ok"], true);
    assert!(v["profiles"].as_array().unwrap().iter().any(|x| x == "default"));
    let (v, _) = call(&mut engine, r#"{"cmd":"load_profile","name":"default"}"#);
    assert_eq!(v["ok"], true);
    let (v, _) = call(&mut engine, r#"{"cmd":"export_json"}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["profile"]["layouts"].as_array().unwrap().len(), 2);

    // 5. 错误分支校验：空行、非法 JSON、缺少 cmd、未知 cmd、索引越界与缺少字段。
    let (v, q) = call(&mut engine, "   ");
    assert_eq!(v["ok"], false);
    assert!(!q);
    let (v, _) = call(&mut engine, "{not json");
    assert_eq!(v["ok"], false);
    let (v, _) = call(&mut engine, r#"{"id":9}"#);
    assert_eq!(v["ok"], false);
    assert_eq!(v["id"], 9);
    let (v, _) = call(&mut engine, r#"{"cmd":"no_such_cmd"}"#);
    assert_eq!(v["ok"], false);
    let (v, _) = call(&mut engine, r#"{"cmd":"switch_layout","idx":99}"#);
    assert_eq!(v["ok"], false);
    let (v, _) = call(&mut engine, r#"{"cmd":"set_mouse"}"#);
    assert_eq!(v["ok"], false);

    // 6. quit 指令必须返回 ok=true 且 should_quit=true。
    let (v, q) = call(&mut engine, r#"{"cmd":"quit","id":999}"#);
    assert_eq!(v["ok"], true);
    assert_eq!(v["id"], 999);
    assert!(q);

    // 清理临时测试目录。
    let _ = std::fs::remove_dir_all(dir);
}

// 计算轨迹点到起止弦直线的垂直距离（像素）。
fn perpendicular_distance_to_chord(
    point_x: f64,
    point_y: f64,
    start_x: f64,
    start_y: f64,
    end_x: f64,
    end_y: f64,
) -> f64 {
    let chord_dx = end_x - start_x;
    let chord_dy = end_y - start_y;
    let chord_len = (chord_dx * chord_dx + chord_dy * chord_dy).sqrt();
    if chord_len <= 1e-9 {
        return ((point_x - start_x).powi(2) + (point_y - start_y).powi(2)).sqrt();
    }
    ((point_x - start_x) * chord_dy - (point_y - start_y) * chord_dx).abs() / chord_len
}

// 计算轨迹点沿起止弦方向的归一化投影进度（0.0 为起点，1.0 为终点）。
fn chord_projection_progress(
    point_x: f64,
    point_y: f64,
    start_x: f64,
    start_y: f64,
    end_x: f64,
    end_y: f64,
) -> f64 {
    let chord_dx = end_x - start_x;
    let chord_dy = end_y - start_y;
    let chord_len_sq = chord_dx * chord_dx + chord_dy * chord_dy;
    if chord_len_sq <= 1e-9 {
        return 1.0;
    }
    ((point_x - start_x) * chord_dx + (point_y - start_y) * chord_dy) / chord_len_sq
}

// 测试 13：校验 HumanFast 拟人极速轨迹的弧线曲率、前段速度峰值非对称分布、落点微散布与零距离空步进。
#[test]
fn trajectory_human_fast_curve_asymmetry_jitter_and_zero_distance() {
    let mut rng = TrajectoryRng::from_seed(20270102);

    // 1. 零距离且无散布时应直接返回空步骤且落点等于目标点。
    let exact_fast_config = MouseMotionConfig {
        mode: MouseTrajectoryMode::HumanFast,
        landing_jitter_px: 0,
        duration_scale: 1.0,
        arc_intensity: 1.0,
    };
    let zero_plan = plan_trajectory(320, 240, 320, 240, exact_fast_config, &mut rng);
    assert_eq!((zero_plan.final_x, zero_plan.final_y), (320, 240));
    assert!(zero_plan.steps.is_empty());

    // 2. landing_jitter_px == 0 时终值精确命中 (target_x, target_y)，且 arc_intensity > 0 产生非直线弧度。
    let (start_x, start_y) = (100, 120);
    let (target_x, target_y) = (520, 360);
    let curved_plan = plan_trajectory(
        start_x,
        start_y,
        target_x,
        target_y,
        exact_fast_config,
        &mut rng,
    );
    assert_eq!((curved_plan.final_x, curved_plan.final_y), (target_x, target_y));
    assert!(curved_plan.steps.len() >= 10);

    let last_step = *curved_plan.steps.last().unwrap();
    assert!((last_step.x - target_x as f64).abs() < 1e-6);
    assert!((last_step.y - target_y as f64).abs() < 1e-6);

    let mut max_perp_deviation = 0.0_f64;
    for step in &curved_plan.steps {
        assert!(step.x.is_finite() && step.y.is_finite());
        assert!(step.wait_micros > 0);
        let deviation = perpendicular_distance_to_chord(
            step.x,
            step.y,
            start_x as f64,
            start_y as f64,
            target_x as f64,
            target_y as f64,
        );
        if deviation > max_perp_deviation {
            max_perp_deviation = deviation;
        }
    }
    assert!(
        max_perp_deviation > 2.0,
        "HumanFast with arc_intensity=1.0 must curve away from straight chord (got {max_perp_deviation:.3}px)"
    );

    // 3. 校验非对称最小急动度曲线：前半程推进距离显著超过总路程一半，且单步位移峰值出现在前半段。
    let midpoint_index = (curved_plan.steps.len() - 1) / 2;
    let midpoint_step = curved_plan.steps[midpoint_index];
    let midpoint_progress = chord_projection_progress(
        midpoint_step.x,
        midpoint_step.y,
        start_x as f64,
        start_y as f64,
        target_x as f64,
        target_y as f64,
    );
    assert!(
        midpoint_progress > 0.56,
        "Asymmetric HumanFast curve should cover >56% chord distance by midpoint (got {midpoint_progress:.3})"
    );

    let mut previous_x = start_x as f64;
    let mut previous_y = start_y as f64;
    let mut peak_step_index = 0usize;
    let mut peak_step_distance = -1.0_f64;
    for (step_index, step) in curved_plan.steps.iter().enumerate() {
        let step_distance = ((step.x - previous_x).powi(2) + (step.y - previous_y).powi(2)).sqrt();
        if step_distance > peak_step_distance {
            peak_step_distance = step_distance;
            peak_step_index = step_index;
        }
        previous_x = step.x;
        previous_y = step.y;
    }
    assert!(
        peak_step_index < (curved_plan.steps.len() * 3) / 5,
        "Velocity peak index {peak_step_index} should appear in early portion of {} steps",
        curved_plan.steps.len()
    );

    // 4. 校验 landing_jitter_px > 0 时全部抽样落点严格落在 ±jitter_px 圆盘内，且非恒定零偏移。
    let jitter_px = 4u8;
    let jitter_config = MouseMotionConfig {
        mode: MouseTrajectoryMode::HumanFast,
        landing_jitter_px: jitter_px,
        duration_scale: 1.0,
        arc_intensity: 1.0,
    };
    let mut saw_nonzero_jitter = false;
    for sample_seed in 1..=64u64 {
        let mut seeded_rng = TrajectoryRng::from_seed(sample_seed * 97 + 13);
        let (sampled_x, sampled_y) = sample_landing_point(400, 300, jitter_px, &mut seeded_rng);
        let sample_dx = sampled_x - 400;
        let sample_dy = sampled_y - 300;
        assert!(sample_dx.abs() <= jitter_px as i32 && sample_dy.abs() <= jitter_px as i32);
        assert!(sample_dx * sample_dx + sample_dy * sample_dy <= (jitter_px as i32).pow(2));

        let jittered_plan =
            plan_trajectory(120, 140, 400, 300, jitter_config, &mut seeded_rng);
        let offset_x = jittered_plan.final_x - 400;
        let offset_y = jittered_plan.final_y - 300;
        assert!(offset_x.abs() <= jitter_px as i32 && offset_y.abs() <= jitter_px as i32);
        assert!(offset_x * offset_x + offset_y * offset_y <= (jitter_px as i32).pow(2));
        if offset_x != 0 || offset_y != 0 {
            saw_nonzero_jitter = true;
        }
        let terminal_step = *jittered_plan.steps.last().unwrap();
        assert!((terminal_step.x - jittered_plan.final_x as f64).abs() < 1e-6);
        assert!((terminal_step.y - jittered_plan.final_y as f64).abs() < 1e-6);
    }
    assert!(saw_nonzero_jitter);
}

// 测试 14：校验 HumanNatural (WindMouse) 模式在短/中/长距离下的收敛性、步数上限 (<= 160) 与落点散布。
#[test]
fn trajectory_human_natural_windmouse_convergence_and_step_cap() {
    let distance_cases = [
        (100, 100, 132, 118),  // 短距离 (~36px)
        (100, 100, 250, 210),  // 中距离 (~186px)
        (80, 90, 680, 490),    // 长距离 (~721px >= 250px，覆盖过冲回拉分支)
        (20, 30, 1620, 930),   // 跨全屏超长距离 (~1836px)
    ];

    for &(start_x, start_y, target_x, target_y) in &distance_cases {
        for seed in 1..=24u64 {
            let jitter_px = if seed % 2 == 0 { 0 } else { 3 };
            let wind_config = MouseMotionConfig {
                mode: MouseTrajectoryMode::HumanNatural,
                landing_jitter_px: jitter_px,
                duration_scale: 1.0,
                arc_intensity: 1.0,
            };
            let mut rng = TrajectoryRng::from_seed(seed * 131 + 7);
            let planned =
                plan_trajectory(start_x, start_y, target_x, target_y, wind_config, &mut rng);

            assert!(!planned.steps.is_empty());
            assert!(
                planned.steps.len() <= 160,
                "WindMouse steps ({}) exceeded 160 cap for case ({start_x},{start_y})->({target_x},{target_y})",
                planned.steps.len()
            );

            let offset_x = planned.final_x - target_x;
            let offset_y = planned.final_y - target_y;
            assert!(offset_x.abs() <= jitter_px as i32 && offset_y.abs() <= jitter_px as i32);
            assert!(offset_x * offset_x + offset_y * offset_y <= (jitter_px as i32).pow(2));

            for step in &planned.steps {
                assert!(step.x.is_finite() && step.y.is_finite());
                assert!(step.wait_micros > 0);
            }
            let final_step = *planned.steps.last().unwrap();
            assert!((final_step.x - planned.final_x as f64).abs() < 1e-6);
            assert!((final_step.y - planned.final_y as f64).abs() < 1e-6);
        }
    }
}

// 测试 15：校验 LinearFast 快速直线模式的共线性、单调前进与自适应步数分级。
#[test]
fn trajectory_linear_fast_colinear_monotonic_and_step_counts() {
    let linear_config = MouseMotionConfig {
        mode: MouseTrajectoryMode::LinearFast,
        landing_jitter_px: 0,
        duration_scale: 1.0,
        arc_intensity: 1.0,
    };
    let mut rng = TrajectoryRng::from_seed(77);

    let short_plan = plan_trajectory(100, 100, 130, 120, linear_config, &mut rng);
    let medium_plan = plan_trajectory(100, 100, 260, 200, linear_config, &mut rng);
    let long_plan = plan_trajectory(100, 100, 1100, 700, linear_config, &mut rng);

    assert!((8..=26).contains(&short_plan.steps.len()));
    assert!((8..=26).contains(&medium_plan.steps.len()));
    assert!((8..=26).contains(&long_plan.steps.len()));
    assert!(short_plan.steps.len() <= medium_plan.steps.len());
    assert!(medium_plan.steps.len() <= long_plan.steps.len());

    let mut previous_progress = 0.0_f64;
    for step in &long_plan.steps {
        let perp_error =
            perpendicular_distance_to_chord(step.x, step.y, 100.0, 100.0, 1100.0, 700.0);
        assert!(
            perp_error < 1e-5,
            "LinearFast step deviated from straight line by {perp_error}"
        );
        let progress = chord_projection_progress(step.x, step.y, 100.0, 100.0, 1100.0, 700.0);
        assert!(
            progress + 1e-9 >= previous_progress && progress <= 1.0 + 1e-9,
            "LinearFast progress must be monotonic: prev={previous_progress}, cur={progress}"
        );
        previous_progress = progress;
    }
    assert!((previous_progress - 1.0).abs() < 1e-6);
}

// 测试 16：全面验证轨迹配置在 ProfileConfig JSON 兼容反序列化、Rust SDK、C FFI 与 JSON-RPC 中的端到端协同。
#[test]
fn trajectory_sdk_ffi_rpc_and_profile_json_roundtrip() {
    // 1. 模式枚举字符串与 FFI 状态码互转及非法值拒绝。
    for (mode, expected_name, expected_code) in [
        (
            MouseTrajectoryMode::LinearFast,
            "linear_fast",
            BAGBUDDY_TRAJECTORY_LINEAR_FAST,
        ),
        (
            MouseTrajectoryMode::HumanFast,
            "human_fast",
            BAGBUDDY_TRAJECTORY_HUMAN_FAST,
        ),
        (
            MouseTrajectoryMode::HumanNatural,
            "human_natural",
            BAGBUDDY_TRAJECTORY_HUMAN_NATURAL,
        ),
    ] {
        assert_eq!(mode.as_str(), expected_name);
        assert_eq!(MouseTrajectoryMode::from_str_lossy(expected_name), Some(mode));
        assert_eq!(mode.to_ffi_code(), expected_code);
        assert_eq!(MouseTrajectoryMode::from_ffi_code(expected_code), Some(mode));
    }
    assert_eq!(MouseTrajectoryMode::from_str_lossy("invalid_mode"), None);
    assert_eq!(MouseTrajectoryMode::from_ffi_code(-1), None);
    assert_eq!(MouseTrajectoryMode::from_ffi_code(99), None);

    // 2. 默认配置与 sanitized 参数边界钳制。
    let default_motion = MouseMotionConfig::default();
    assert_eq!(default_motion.mode, MouseTrajectoryMode::HumanFast);
    assert_eq!(default_motion.landing_jitter_px, 2);
    assert!((default_motion.duration_scale - 1.0).abs() < 1e-9);
    assert!((default_motion.arc_intensity - 1.0).abs() < 1e-9);

    let clamped_motion = MouseMotionConfig {
        mode: MouseTrajectoryMode::HumanNatural,
        landing_jitter_px: 200,
        duration_scale: 0.01,
        arc_intensity: 9.5,
    }
    .sanitized();
    assert_eq!(clamped_motion.landing_jitter_px, 32);
    assert!((clamped_motion.duration_scale - 0.25).abs() < 1e-9);
    assert!((clamped_motion.arc_intensity - 2.5).abs() < 1e-9);

    // 3. 旧版 JSON 缺省 mouse_motion 字段时自动反序列化为 HumanFast + ±2px，且自定义字段可无损往返。
    let legacy_engine = BagbuddyEngine::from_json(&sample_two_region_json()).unwrap();
    assert_eq!(
        legacy_engine.mouse_motion_config(),
        MouseMotionConfig::default()
    );

    let dir = temp_test_dir("traj_e2e");
    let mut sdk_engine = BagbuddyEngine::new(&dir);
    assert_eq!(sdk_engine.mouse_motion_config().mode, MouseTrajectoryMode::HumanFast);
    assert_eq!(sdk_engine.mouse_motion_config().landing_jitter_px, 2);

    sdk_engine.set_trajectory_mode(MouseTrajectoryMode::HumanNatural);
    sdk_engine.set_landing_jitter_px(5);
    assert_eq!(
        sdk_engine.mouse_motion_config().mode,
        MouseTrajectoryMode::HumanNatural
    );
    assert_eq!(sdk_engine.mouse_motion_config().landing_jitter_px, 5);

    sdk_engine.set_mouse_motion_config(MouseMotionConfig {
        mode: MouseTrajectoryMode::LinearFast,
        landing_jitter_px: 3,
        duration_scale: 1.5,
        arc_intensity: 0.6,
    });
    sdk_engine.save_profile().unwrap();
    let active_profile = sdk_engine.active_config().to_string();
    let exported_json = sdk_engine.export_json().unwrap();
    let reloaded_engine = BagbuddyEngine::from_json(&exported_json).unwrap();
    assert_eq!(
        reloaded_engine.mouse_motion_config().mode,
        MouseTrajectoryMode::LinearFast
    );
    assert_eq!(reloaded_engine.mouse_motion_config().landing_jitter_px, 3);
    assert!((reloaded_engine.mouse_motion_config().duration_scale - 1.5).abs() < 1e-9);
    assert!((reloaded_engine.mouse_motion_config().arc_intensity - 0.6).abs() < 1e-9);

    let mut disk_reloaded = BagbuddyEngine::new(&dir);
    disk_reloaded.load_profile(&active_profile).unwrap();
    assert_eq!(
        disk_reloaded.mouse_motion_config(),
        reloaded_engine.mouse_motion_config()
    );

    // 4. C ABI FFI 轨迹与落点微散布读写、参数钳制以及空指针/非法枚举值安全防护。
    unsafe {
        assert_eq!(bagbuddy_get_trajectory_mode(ptr::null()), -1);
        assert_eq!(
            bagbuddy_set_trajectory_mode(ptr::null_mut(), BAGBUDDY_TRAJECTORY_HUMAN_FAST),
            0
        );
        assert_eq!(bagbuddy_get_landing_jitter(ptr::null()), -1);
        assert_eq!(bagbuddy_set_landing_jitter(ptr::null_mut(), 2), 0);
        assert_eq!(
            bagbuddy_set_motion_params(ptr::null_mut(), BAGBUDDY_TRAJECTORY_HUMAN_FAST, 2, 1.0, 1.0),
            0
        );

        let sample_c = CString::new(sample_two_region_json()).unwrap();
        let handle = bagbuddy_create_from_json(sample_c.as_ptr());
        assert!(!handle.is_null());
        assert_eq!(
            bagbuddy_get_trajectory_mode(handle),
            BAGBUDDY_TRAJECTORY_HUMAN_FAST
        );
        assert_eq!(bagbuddy_get_landing_jitter(handle), 2);

        assert_eq!(
            bagbuddy_set_trajectory_mode(handle, BAGBUDDY_TRAJECTORY_HUMAN_NATURAL),
            1
        );
        assert_eq!(
            bagbuddy_get_trajectory_mode(handle),
            BAGBUDDY_TRAJECTORY_HUMAN_NATURAL
        );
        // 非法轨迹枚举码应被安全拒绝且不破坏原模式。
        assert_eq!(bagbuddy_set_trajectory_mode(handle, 42), 0);
        assert_eq!(
            bagbuddy_get_trajectory_mode(handle),
            BAGBUDDY_TRAJECTORY_HUMAN_NATURAL
        );

        assert_eq!(bagbuddy_set_landing_jitter(handle, 6), 1);
        assert_eq!(bagbuddy_get_landing_jitter(handle), 6);

        assert_eq!(
            bagbuddy_set_motion_params(handle, BAGBUDDY_TRAJECTORY_LINEAR_FAST, 4, 1.25, 0.8),
            1
        );
        assert_eq!(
            bagbuddy_get_trajectory_mode(handle),
            BAGBUDDY_TRAJECTORY_LINEAR_FAST
        );
        assert_eq!(bagbuddy_get_landing_jitter(handle), 4);
        assert_eq!(bagbuddy_set_motion_params(handle, -9, 2, 1.0, 1.0), 0);
        assert_eq!(
            bagbuddy_get_trajectory_mode(handle),
            BAGBUDDY_TRAJECTORY_LINEAR_FAST
        );

        bagbuddy_destroy(handle);
    }

    // 5. JSON-RPC status 字段检查与 set_motion 正常修改及非法模式报错。
    let mut rpc_engine = BagbuddyEngine::from_json(&sample_two_region_json()).unwrap();
    let call_rpc = |eng: &mut BagbuddyEngine, request: &str| -> Value {
        let (response_line, should_quit) = handle_rpc_line(eng, request);
        assert!(!should_quit);
        serde_json::from_str(&response_line).expect("valid JSON-RPC response")
    };

    let status_initial = call_rpc(&mut rpc_engine, r#"{"cmd":"status","id":1}"#);
    assert_eq!(status_initial["ok"], true);
    assert_eq!(status_initial["trajectory_mode"], "human_fast");
    assert_eq!(status_initial["landing_jitter_px"], 2);

    let set_resp = call_rpc(
        &mut rpc_engine,
        r#"{"cmd":"set_motion","mode":"human_natural","jitter_px":5,"duration_scale":1.2,"arc_intensity":0.9,"id":2}"#,
    );
    assert_eq!(set_resp["ok"], true);
    assert_eq!(set_resp["id"], 2);
    assert_eq!(rpc_engine.mouse_motion_config().mode, MouseTrajectoryMode::HumanNatural);
    assert_eq!(rpc_engine.mouse_motion_config().landing_jitter_px, 5);

    let status_updated = call_rpc(&mut rpc_engine, r#"{"cmd":"status"}"#);
    assert_eq!(status_updated["trajectory_mode"], "human_natural");
    assert_eq!(status_updated["landing_jitter_px"], 5);

    let alias_resp = call_rpc(
        &mut rpc_engine,
        r#"{"cmd":"set_motion","trajectory_mode":"linear_fast","landing_jitter_px":0}"#,
    );
    assert_eq!(alias_resp["ok"], true);
    assert_eq!(rpc_engine.mouse_motion_config().mode, MouseTrajectoryMode::LinearFast);
    assert_eq!(rpc_engine.mouse_motion_config().landing_jitter_px, 0);

    let invalid_resp = call_rpc(
        &mut rpc_engine,
        r#"{"cmd":"set_motion","mode":"unknown_curve","id":3}"#,
    );
    assert_eq!(invalid_resp["ok"], false);
    assert_eq!(invalid_resp["id"], 3);
    assert_eq!(rpc_engine.mouse_motion_config().mode, MouseTrajectoryMode::LinearFast);

    let _ = std::fs::remove_dir_all(dir);
}
