// 引入无头核心引擎与事件回调 trait。
use controller_bagbuddy::api::{BagbuddyCallbacks, BagbuddyEngine};
// 引入 JSON-RPC 单行命令处理器。
use controller_bagbuddy::cli::handle_rpc_line;
// 引入配置文件读写与名称清洗模块。
use controller_bagbuddy::config;
// 引入全部 C ABI / FFI 导出函数与步进状态常量。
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
