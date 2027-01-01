//! GUI 应用主状态与业务逻辑模块：封装 BagbuddyApp、界面/区域编辑、配置持久化、鼠标导航、键盘输入及 eframe::App 生命周期

use crate::config; // 引入多配置文件读写与名称规范化模块
use crate::i18n::{load_ui_lang, save_ui_lang, tr, tr_fmt, UiLang}; // 引入界面语言加载/保存与翻译工具
use crate::keys::{
    default_hotkeys, egui_key_to_keysym, is_cell_like_action, norm_keysym,
    pretty_key, vk_to_keysym,
}; // 引入默认热键、键名规范化/美化与 egui/Win32 键码映射
use crate::model::{
    clear_region_links, compute_region, fix_region_links, link_regions_auto, parse_pos_float,
    step_navigation, FeaturePoint, Layout, ProfileConfig, Region, StepOutcome,
}; // 引入核心数据模型、网格步进与跨区链接算法
use crate::overlay::{OverlaySnapshot, ScreenOverlay}; // 引入屏幕透明覆盖层控制器与绘制快照
use crate::platform; // 引入平台抽象层（鼠标移动、剪贴板、进程优先级、Win32 按键查询）
use crate::ui; // 引入各 UI 子面板与弹窗渲染模块
use crate::workers::{BackgroundWorkers, WorkerEvent, WorkerSharedState}; // 引入后台热键轮询与特征色点检测工作线程
use image::RgbImage; // 引入内存中 RGB 截图缓冲类型
use std::collections::{BTreeMap, HashMap}; // 引入有序热键映射与去抖时间戳哈希表
use std::path::PathBuf; // 引入应用数据目录路径类型
use std::sync::mpsc::{self, Receiver, Sender}; // 引入后台工作线程事件通道
use std::sync::Arc; // 引入线程安全引用计数指针，用于包装后台唤醒回调
use std::time::{Duration, Instant}; // 引入时间间隔与高精度计时点

/// 按键捕获目标枚举：区分绑定到功能热键还是绑定到某个界面的直达切换键
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureTarget {
    Hotkey(String), // 绑定全局/功能动作热键（值为动作键名）
    Layout(usize), // 绑定第 usize 个界面的专属切换热键
}

/// 画布鼠标左键拖拽模式枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    New, // 在空白处重新框选区域矩形
    Move, // 整体平移当前选中区域
    Nw, // 拖动左上角点缩放区域
    Ne, // 拖动右上角点缩放区域
    Sw, // 拖动左下角点缩放区域
    Se, // 拖动右下角点缩放区域
}

/// 特征色点配置弹窗的临时编辑状态
#[derive(Debug, Clone)]
pub struct FeatureDialogState {
    pub layout_idx: usize, // 所属界面的索引
    pub points: Vec<FeaturePoint>, // 编辑中的特征色点列表
    pub tol_buf: String, // 颜色容差输入框文本缓冲
    pub selected: Option<usize>, // 列表中当前选中的特征点索引
    pub pick_on: bool, // 是否正处于画布点击取色模式
    pub hint: String, // 底部动态提示文案
    pub hint_color: egui::Color32, // 底部提示文字颜色
}

/// 区域跨区链接选择弹窗的临时状态
#[derive(Debug, Clone)]
pub struct LinkDialogState {
    pub src_idx: usize, // 发起链接的源区域下标
    pub choices: Vec<usize>, // 除源区域外的候选目标区域下标列表
    pub selected_choice: usize, // 当前在候选列表中的选中位置
}

/// 全部快捷键设置弹窗的临时编辑状态
#[derive(Debug, Clone)]
pub struct HotkeyDialogState {
    pub keys: BTreeMap<String, String>, // 编辑中的功能动作快捷键副本
    pub layout_keys: Vec<String>, // 编辑中的各界面直达切换热键副本
    pub waiting: Option<CaptureTarget>, // 当前正在等待按键录入的目标项
    pub hint: String, // 弹窗底部监听状态提示文案
}

/// 居中模态对话框类型枚举（同一时刻最多显示一个模态框）
#[derive(Debug, Clone)]
pub enum ModalDialog {
    Alert {
        title: String, // 提示弹窗标题
        message: String, // 提示正文内容
    },
    RenameLayout {
        idx: usize, // 待重命名的界面索引
        buf: String, // 名称输入缓冲
    },
    RenameRegion {
        idx: usize, // 待重命名的区域索引
        buf: String, // 名称输入缓冲
    },
    ConfirmNewBox {
        w: f64, // 新框选区域的宽度
        h: f64, // 新框选区域的高度
        old_rect: (f64, f64, f64, f64), // 取消时用于回滚的旧矩形四边坐标
    },
    ConfirmClearFeatures, // 确认清空特征色点列表
    SwitchConfigInput {
        buf: String, // 手动切换配置时的目标名称输入缓冲
    },
    ConfirmSwitchSave {
        target: String, // 切换配置前询问是否保存当前配置，记录目标配置名
    },
    NewConfigInput {
        buf: String, // 新建配置文件名称输入缓冲
    },
    ConfirmNewSave {
        new_name: String, // 新建配置前询问是否保存当前配置，记录新配置名
    },
    SaveAsInput {
        buf: String, // 另存为配置文件名称输入缓冲
    },
    ConfirmSaveAsOverwrite {
        new_name: String, // 另存为目标已存在时的覆盖确认
    },
    ConfirmDeleteConfig {
        name: String, // 待删除的配置文件名确认
    },
}

/// Controller-Bagbuddy 主应用状态结构体
pub struct BagbuddyApp {
    pub app_dir: PathBuf, // 应用配置与数据根目录
    pub ui_lang: UiLang, // 当前界面显示语言（中文/英文）

    pub active_config: String, // 当前已加载并激活的配置文件名
    pub config_combo_selected: String, // 左侧下拉框当前选中的配置文件名
    pub config_names: Vec<String>, // configs 目录下扫描到的全部配置文件名列表

    pub layouts: Vec<Layout>, // 当前配置下的全部界面（Layout）集合
    pub layout_i: usize, // 当前激活界面的下标
    pub cur: usize, // 当前界面内选中区域（Region）的下标
    pub cell_index: usize, // 当前区域内的焦点格子线性下标（行优先）
    pub hotkeys: BTreeMap<String, String>, // 功能动作到按键名（keysym）的映射表
    pub cross_region: bool, // 是否启用越界自动跨区跳转

    pub global_lock: bool, // 全局锁定开关（开启时禁止拖拽/微调任何区域）
    pub draw_border: bool, // 启用鼠标步进时是否自动联动开启透明屏幕边框
    pub mouse_on: bool, // 鼠标网格步进导航主开关状态
    pub overlay_on: bool, // 屏幕透明边框覆盖层当前是否处于显示状态

    pub cols_buf: String, // 左侧面板列数文本输入框缓冲
    pub rows_buf: String, // 左侧面板行数文本输入框缓冲

    pub status_text: String, // 左侧面板底部灰色状态栏文本

    pub image: Option<RgbImage>, // 当前加载的背包截图原始 RGB 图像
    pub texture: Option<egui::TextureHandle>, // 上传至 GPU 的截图纹理缓存句柄
    pub image_version: u64, // 每次替换截图递增的版本号，用于驱动纹理重建
    pub loaded_texture_version: u64, // 当前 GPU 纹理对应的截图版本号

    pub canvas_scale: f64, // 画布当前缩放比例（原图到屏幕）
    pub canvas_offset_x: f64, // 画布当前 X 方向居中偏移
    pub canvas_offset_y: f64, // 画布当前 Y 方向居中偏移
    pub drag_mode: Option<DragMode>, // 当前正在进行的鼠标拖拽模式
    pub drag_start: (f64, f64), // 拖拽起点在原图坐标系下的位置
    pub drag_orig_rect: (f64, f64, f64, f64), // 拖拽开始前区域的原始矩形坐标

    pub capturing: Option<CaptureTarget>, // 当前主界面正在捕获快捷键的目标项
    pub capture_started: Instant, // 按键捕获启动时刻（驱动胶囊闪烁动效）
    pub capture_feedback: Option<(bool, String, Instant)>, // 短暂展示的按键绑定反馈（成功标志、文案、时刻）
    pub recently_bound: Option<(CaptureTarget, Instant)>, // 刚刚完成绑定的目标项及时间（用于绿色高亮）
    pub ui_wants_keyboard: bool, // 上一帧 egui 文本框是否占用键盘输入（同步给后台防误触）

    pub feature_dlg: Option<FeatureDialogState>, // 特征色点配置浮动窗口状态
    pub link_dlg: Option<LinkDialogState>, // 区域跨区链接选择弹窗状态
    pub hotkey_dlg: Option<HotkeyDialogState>, // 全部快捷键设置窗口状态
    pub switcher_open: bool, // 悬浮界面快速切换器窗口显隐开关
    pub modal: Option<ModalDialog>, // 当前打开的居中模态弹窗状态

    pub overlay: ScreenOverlay, // 原生屏幕穿透覆盖层句柄
    workers: Option<BackgroundWorkers>, // 后台热键轮询与屏幕取色检测线程管理器
    worker_tx: Sender<WorkerEvent>, // 后台事件发送端（用于启动工作线程时克隆）
    worker_rx: Receiver<WorkerEvent>, // 后台事件接收端（UI 帧循环中消费）

    last_toggle_ts: Option<Instant>, // 上次切换主启用状态的时间戳（350ms 防抖）
    last_action_fire: HashMap<String, Instant>, // 每个动作最近一次触发时间戳（按动作类型限频防抖）
    last_worker_sync: Instant, // 上次同步状态快照到后台线程的时刻
    worker_dirty: bool, // 后台状态快照脏标志（置 true 时本帧末尾立即同步）
}

impl BagbuddyApp {
    /// 构造应用实例：加载语言与活动配置，初始化 UI 状态并启动后台热键/色点监听线程
    pub fn new(app_dir: PathBuf, cc: &eframe::CreationContext<'_>) -> Self {
        let ui_lang = load_ui_lang(&app_dir); // 读取持久化的中英文界面偏好
        let (active_config, profile) = config::load_active_profile(&app_dir); // 加载当前激活的游戏配置文件
        let config_names = config::list_config_names(&app_dir); // 枚举所有可选配置文件名

        let (worker_tx, worker_rx) = mpsc::channel(); // 创建后台线程向主界面投递事件的通道
        let overlay = ScreenOverlay::new(); // 初始化透明覆盖层控制器

        // 提取首个界面的首个区域，用于初始化列/行输入框文本
        let first_reg = profile
            .layouts
            .first()
            .and_then(|l| l.regions.first())
            .cloned()
            .unwrap_or_default();

        // 组装应用主状态结构体
        let mut app = Self {
            app_dir, // 保存应用目录
            ui_lang, // 保存当前语言
            config_combo_selected: active_config.clone(), // 下拉框默认选中当前活动配置
            active_config, // 当前活动配置名
            config_names, // 全部配置名称列表
            layouts: profile.layouts, // 载入界面列表
            layout_i: 0, // 默认选中第 0 个界面
            cur: 0, // 默认选中第 0 个区域
            cell_index: 0, // 默认焦点位于第 0 格
            hotkeys: profile.hotkeys, // 载入快捷键映射
            cross_region: profile.cross_region, // 载入跨区跳转开关
            global_lock: true, // 默认开启全局锁定防止误拖框选
            draw_border: true, // 默认启用步进时同步显示边框
            mouse_on: false, // 启动时默认关闭鼠标步进控制
            overlay_on: false, // 启动时默认隐藏屏幕覆盖层
            cols_buf: first_reg.cols.to_string(), // 初始化列数输入缓冲
            rows_buf: first_reg.rows.to_string(), // 初始化行数输入缓冲
            status_text: tr(ui_lang, "status_load").to_string(), // 初始状态提示语
            image: None, // 初始未载入截图
            texture: None, // 初始无 GPU 纹理
            image_version: 0, // 截图初始版本号
            loaded_texture_version: 0, // 纹理初始版本号
            canvas_scale: 1.0, // 默认画布缩放 1.0
            canvas_offset_x: 0.0, // 默认画布 X 偏移 0
            canvas_offset_y: 0.0, // 默认画布 Y 偏移 0
            drag_mode: None, // 初始无拖拽操作
            drag_start: (0.0, 0.0), // 初始拖拽起点
            drag_orig_rect: (0.0, 0.0, 0.0, 0.0), // 初始备份矩形
            capturing: None, // 初始未处于按键捕获状态
            capture_started: Instant::now(), // 初始化捕获计时器
            capture_feedback: None, // 初始无绑定反馈
            recently_bound: None, // 初始无刚绑定记录
            ui_wants_keyboard: false, // 初始无文本框占用键盘
            feature_dlg: None, // 特征点弹窗关闭
            link_dlg: None, // 链接弹窗关闭
            hotkey_dlg: None, // 快捷键弹窗关闭
            switcher_open: false, // 悬浮切换器关闭
            modal: None, // 无模态弹窗
            overlay, // 屏幕覆盖层控制器
            workers: None, // 工作线程稍后启动
            worker_tx, // 通道发送端
            worker_rx, // 通道接收端
            last_toggle_ts: None, // 无历史开关时间戳
            last_action_fire: HashMap::new(), // 空动作去抖表
            last_worker_sync: Instant::now(), // 初始化后台同步时间戳
            worker_dirty: false, // 初始非脏
        };

        let initial_state = app.worker_snapshot(); // 生成初始后台共享状态快照
        let ctx = cc.egui_ctx.clone(); // 克隆 egui 上下文供唤醒闭包请求重绘
        // 启动后台热键轮询与屏幕特征色点检测线程（使用解耦的唤醒回调而非直接传 egui::Context）
        app.workers = Some(BackgroundWorkers::start(
            initial_state, // 初始共享状态
            app.worker_tx.clone(), // 事件发送端
            Arc::new(move || ctx.request_repaint()), // 有后台事件时唤醒 egui 重绘
        ));
        app // 返回构建完成的应用实例
    }

    /// 返回当前已载入截图的像素尺寸 (宽, 高)
    pub fn img_size(&self) -> Option<(u32, u32)> {
        self.image.as_ref().map(|im| (im.width(), im.height()))
    }

    /// 构建推送给后台工作线程的只读共享状态快照
    pub fn worker_snapshot(&self) -> WorkerSharedState {
        WorkerSharedState {
            layouts: self.layouts.clone(), // 克隆界面配置（含特征色点与切换键）
            layout_i: self.layout_i, // 当前激活界面下标
            hotkeys: self.hotkeys.clone(), // 当前快捷键映射
            mouse_on: self.mouse_on, // 鼠标步进是否已激活
            // 当主界面捕获热键、快捷键窗口监听按键，或未激活时文本框/模态框占用键盘时暂停全局热键
            capturing: self.capturing.is_some()
                || self
                    .hotkey_dlg
                    .as_ref()
                    .map(|d| d.waiting.is_some())
                    .unwrap_or(false)
                || (!self.mouse_on && (self.ui_wants_keyboard || self.modal.is_some())),
            img_size: self.img_size(), // 当前截图分辨率（用于特征点坐标缩放到屏幕）
        }
    }

    /// 标记后台状态已变更，等待当前帧结束时刷新到工作线程
    pub fn mark_worker_dirty(&mut self) {
        self.worker_dirty = true;
    }

    /// 若状态变脏或距上次同步已超过 250ms，则推送最新快照给后台工作线程
    pub fn flush_worker_sync(&mut self) {
        if self.worker_dirty || self.last_worker_sync.elapsed() > Duration::from_millis(250) {
            if let Some(ref w) = self.workers {
                w.sync_state(self.worker_snapshot()); // 写入共享互斥锁状态
            }
            self.worker_dirty = false; // 清除脏标记
            self.last_worker_sync = Instant::now(); // 更新同步时刻
        }
    }

    /// 保证 layouts、regions 非空，且 layout_i 与 cur 始终处于合法下标范围内
    pub fn ensure_valid_indices(&mut self) {
        if self.layouts.is_empty() {
            self.layouts.push(Layout::default()); // 至少保底存在一个默认界面
        }
        self.layout_i = self.layout_i.min(self.layouts.len() - 1); // 钳制界面索引
        if self.layouts[self.layout_i].regions.is_empty() {
            self.layouts[self.layout_i].regions.push(Region::default()); // 至少保底存在一个默认区域
        }
        self.cur = self.cur.min(self.layouts[self.layout_i].regions.len() - 1); // 钳制区域索引
    }

    /// 获取当前选中界面的不可变引用
    pub fn cur_layout(&self) -> &Layout {
        &self.layouts[self.layout_i.min(self.layouts.len().saturating_sub(1))]
    }

    /// 获取当前选中界面的可变引用（先确保索引合法）
    pub fn cur_layout_mut(&mut self) -> &mut Layout {
        self.ensure_valid_indices(); // 防止越界
        let idx = self.layout_i; // 缓存界面索引
        &mut self.layouts[idx] // 返回可变引用
    }

    /// 获取当前选中区域的不可变引用
    pub fn cur_region(&self) -> &Region {
        let lay = self.cur_layout(); // 获取当前界面
        &lay.regions[self.cur.min(lay.regions.len().saturating_sub(1))] // 安全索引当前区域
    }

    /// 获取当前选中区域的可变引用（先确保索引合法）
    pub fn cur_region_mut(&mut self) -> &mut Region {
        self.ensure_valid_indices(); // 防止越界
        let li = self.layout_i; // 当前界面下标
        let ri = self.cur; // 当前区域下标
        &mut self.layouts[li].regions[ri] // 返回可变引用
    }

    /// 将当前选中区域的列数与行数同步到左侧面板的文本输入缓冲
    pub fn sync_region_buffers(&mut self) {
        self.ensure_valid_indices(); // 校验下标
        let (cols, rows) = {
            let r = self.cur_region(); // 读取当前区域
            (r.cols, r.rows) // 提取列数与行数
        };
        self.cols_buf = cols.to_string(); // 更新列数输入框
        self.rows_buf = rows.to_string(); // 更新行数输入框
    }

    /// 判断当前区域是否处于锁定状态（全局锁开启或该区域单独锁定均视为锁定）
    pub fn region_is_locked(&self) -> bool {
        if self.global_lock {
            return true; // 全局锁优先
        }
        self.cur_region().locked // 返回当前区域自身锁定标志
    }

    /// 构造按钮标题末尾的快捷键提示后缀（如 `"  [F9]"`），未绑定时返回空字符串
    pub fn hk_suffix(&self, act: &str) -> String {
        let k = pretty_key(self.hotkeys.get(act).map(|s| s.as_str()).unwrap_or("")); // 美化键名
        if k.is_empty() {
            String::new() // 未绑定不显示括号
        } else {
            format!("  [{k}]") // 拼接带方括号的快捷键提示
        }
    }

    /// 弹出通用信息/警告居中模态框
    pub fn show_alert(&mut self, title: impl Into<String>, message: impl Into<String>) {
        self.modal = Some(ModalDialog::Alert {
            title: title.into(), // 弹窗标题
            message: message.into(), // 弹窗正文
        });
    }

    /// 在中文与英文之间切换界面语言并持久化到磁盘
    pub fn toggle_language(&mut self) {
        self.ui_lang = self.ui_lang.toggle(); // 切换枚举值
        save_ui_lang(&self.app_dir, self.ui_lang); // 保存到 ui_lang.json
        self.status_text = tr(self.ui_lang, "lang_switched").to_string(); // 更新状态提示
    }

    /// 若透明覆盖层处于开启状态，重新生成快照并刷新屏幕绘制
    pub fn refresh_overlay(&self) {
        if self.overlay_on {
            let snap = OverlaySnapshot::from_layout(self.cur_layout(), self.cur, self.img_size()); // 构建最新覆盖层快照
            self.overlay.show(snap); // 推送给覆盖层窗口重绘
        }
    }

    /// 显式开启或关闭屏幕透明边框覆盖层
    pub fn set_overlay(&mut self, on: bool) {
        self.overlay_on = on; // 记录开关状态
        if on {
            let snap = OverlaySnapshot::from_layout(self.cur_layout(), self.cur, self.img_size()); // 生成绘制快照
            self.overlay.show(snap); // 显示透明穿透窗口
        } else {
            self.overlay.hide(); // 隐藏透明窗口
        }
    }

    /// 翻转屏幕透明边框覆盖层的显示状态并更新状态栏文案
    pub fn toggle_overlay(&mut self) {
        let next = !self.overlay_on; // 取反目标状态
        self.set_overlay(next); // 执行显隐切换
        self.status_text = tr(
            self.ui_lang, // 当前语言
            if next {
                "overlay_status_on" // 覆盖层已开启
            } else {
                "overlay_status_off" // 覆盖层已关闭
            },
        )
        .to_string();
    }

    /// 翻转全局区域锁定开关并更新状态栏提示
    pub fn toggle_global_lock(&mut self) {
        self.global_lock = !self.global_lock; // 取反全局锁状态
        self.status_text = tr(
            self.ui_lang, // 当前语言
            if self.global_lock { "lock_on" } else { "lock_off" }, // 对应文案键
        )
        .to_string();
    }

    /// 切换“鼠标网格步进”主激活状态（带 350ms 防抖，自动联动全局锁与透明边框覆盖层）
    pub fn toggle_active(&mut self) {
        let now = Instant::now(); // 记录当前触发时刻
        if let Some(prev) = self.last_toggle_ts {
            if now.duration_since(prev) < Duration::from_millis(350) {
                return; // 350ms 内重复触发忽略，避免按键抖动反复开关
            }
        }
        self.last_toggle_ts = Some(now); // 更新防抖时间戳

        if self.mouse_on {
            self.stop_mouse(); // 关闭鼠标导航并恢复正常进程优先级
            if self.draw_border {
                self.set_overlay(false); // 若联动边框已勾，则一并隐藏覆盖层
            }
            self.status_text = tr(self.ui_lang, "closed").to_string(); // 显示已关闭提示
        } else {
            self.global_lock = true; // 激活时自动开启全局锁定保护区域不被误改
            self.start_mouse(); // 开启鼠标导航与高优先级
            let name = self.cur_layout().name.clone(); // 当前界面名称
            if self.draw_border {
                self.set_overlay(true); // 联动打开全屏网格覆盖层
                self.status_text = tr_fmt(self.ui_lang, "activated_border", &[("name", &name)]); // 提示已激活并显示边框
            } else {
                self.status_text = tr_fmt(self.ui_lang, "activated", &[("name", &name)]); // 提示已激活
            }
        }
        self.mark_worker_dirty(); // 通知后台工作线程更新运行态
    }

    /// 启动鼠标步进控制，在 Windows 上提升进程优先级以降低输入延迟
    fn start_mouse(&mut self) {
        if !platform::IS_WINDOWS {
            // 非 Windows 平台弹窗提示鼠标注入仅支持 Windows
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "mouse_win_only"),
            );
        }
        self.mouse_on = true; // 置位激活标志
        self.status_text = tr(self.ui_lang, "mouse_status_on").to_string(); // 更新状态文本
        platform::set_process_priority(true); // 提升进程优先级保障热键响应及时
        if self.overlay_on {
            self.overlay.pin_top(); // 确保覆盖层置顶于游戏窗口之上
        }
        self.mark_worker_dirty(); // 标记后台状态需同步
    }

    /// 停止鼠标步进控制并恢复普通进程优先级
    fn stop_mouse(&mut self) {
        self.mouse_on = false; // 清除激活标志
        self.status_text = tr(self.ui_lang, "mouse_status_off").to_string(); // 更新状态文本
        platform::set_process_priority(false); // 恢复常规进程优先级
        self.mark_worker_dirty(); // 标记后台状态需同步
    }

    /// 切换到指定下标的界面，重置选中区域与焦点格并刷新覆盖层
    pub fn switch_layout(&mut self, idx: usize) {
        if self.layouts.is_empty() {
            return; // 空界面列表直接返回
        }
        self.layout_i = idx % self.layouts.len(); // 模运算防止越界
        self.cur = 0; // 切界面后默认选中首个区域
        self.cell_index = 0; // 重置焦点格至 0 号格
        self.sync_region_buffers(); // 同步行列输入框
        let name = self.cur_layout().name.clone(); // 当前界面名
        let key = pretty_key(&self.cur_layout().switch_key); // 界面切换热键显示名
        self.status_text = tr_fmt(
            self.ui_lang,
            "layout_cur", // 格式化当前界面与热键状态提示
            &[("name", &name), ("key", &key)],
        );
        self.refresh_overlay(); // 同步刷新覆盖层
        self.mark_worker_dirty(); // 同步当前界面下标给后台线程
    }

    /// 按相对偏移量循环切换上一个或下一个界面
    pub fn switch_layout_delta(&mut self, delta: isize) {
        if self.layouts.is_empty() {
            return; // 无界面时跳过
        }
        let n = self.layouts.len() as isize; // 界面总数
        let next = (self.layout_i as isize + delta).rem_euclid(n) as usize; // 欧几里得取模实现循环回绕
        self.switch_layout(next); // 执行切换
    }

    /// 新增一个默认 1920×1080 空白界面并切换过去、自动保存配置
    pub fn add_layout(&mut self) {
        let n = self.layouts.len() + 1; // 新界面默认序号
        self.layouts.push(Layout {
            name: format!("界面{n}"), // 默认命名“界面N”
            switch_key: String::new(), // 初始无专属切换键
            res_w: "1920".to_string(), // 默认目标宽 1920
            res_h: "1080".to_string(), // 默认目标高 1080
            regions: vec![Region::default()], // 包含一个默认区域
            feature_points: Vec::new(), // 初始无特征色点
        });
        self.layout_i = self.layouts.len() - 1; // 选中新建的界面
        self.cur = 0; // 选中首个区域
        self.cell_index = 0; // 重置格子索引
        self.sync_region_buffers(); // 同步行列输入框
        self.save_active_profile(); // 立即持久化保存
        self.refresh_overlay(); // 刷新覆盖层
        self.mark_worker_dirty(); // 同步后台线程
    }

    /// 复制当前界面（清空切换热键避免冲突）并切换至副本、自动保存
    pub fn dup_layout(&mut self) {
        let src = self.cur_layout().clone(); // 深拷贝当前界面
        let mut copy = src; // 创建副本变量
        copy.name = format!("{} 副本", copy.name); // 名称追加“ 副本”后缀
        copy.switch_key.clear(); // 清空快捷键防止与原界面冲突
        self.layouts.push(copy); // 追加到界面列表末尾
        self.layout_i = self.layouts.len() - 1; // 选中新副本
        self.cur = 0; // 重置区域下标
        self.cell_index = 0; // 重置格点下标
        self.sync_region_buffers(); // 同步输入框
        self.save_active_profile(); // 持久化保存
        self.refresh_overlay(); // 刷新覆盖层
        self.mark_worker_dirty(); // 同步后台线程
    }

    /// 删除当前选中界面（至少保留最后一个界面），并自动保存
    pub fn del_layout(&mut self) {
        if self.layouts.len() <= 1 {
            // 仅剩 1 个界面时弹窗阻止删除
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "keep_one_layout"),
            );
            return;
        }
        self.layouts.remove(self.layout_i); // 移除当前界面
        self.layout_i = self.layout_i.min(self.layouts.len() - 1); // 修正激活界面下标
        self.cur = 0; // 重置当前区域
        self.cell_index = 0; // 重置焦点格
        self.sync_region_buffers(); // 同步行列输入缓冲
        self.save_active_profile(); // 保存修改到磁盘
        self.refresh_overlay(); // 刷新覆盖层
        self.mark_worker_dirty(); // 同步后台线程
    }

    /// 选中当前界面内指定下标的区域，并自动补齐单格宽高、刷新 UI 与覆盖层
    pub fn select_region(&mut self, idx: usize) {
        let n = self.cur_layout().regions.len(); // 当前界面区域总数
        if n == 0 {
            return; // 空列表不处理
        }
        self.cur = idx % n; // 安全取模索引
        self.cell_index = 0; // 切区后重置焦点格为 0
        self.cur_region_mut().auto_fill_cell_size(); // 若单格尺寸为空则自动推算填充
        self.sync_region_buffers(); // 同步行列输入框
        self.refresh_overlay(); // 刷新屏幕覆盖层高亮区域
    }

    /// 按相对步进循环切换上一个或下一个区域
    pub fn select_region_delta(&mut self, delta: isize) {
        let n = self.cur_layout().regions.len(); // 区域总数
        if n == 0 {
            return; // 空列表返回
        }
        let next = (self.cur as isize + delta).rem_euclid(n as isize) as usize; // 循环回绕目标下标
        self.select_region(next); // 执行切区
    }

    /// 基于当前区域向右下偏移 30px 创建一个新区域并选中
    pub fn add_region(&mut self) {
        let img_size = self.img_size(); // 获取原图尺寸用于边界裁剪
        let cur = self.cur; // 当前区域下标
        let lay = self.cur_layout_mut(); // 可变借用当前界面
        let n = lay.regions.len() + 1; // 新区域默认序号
        let base = lay.regions[cur.min(lay.regions.len() - 1)].clone(); // 参照当前区域规格
        let mut nr = Region {
            name: format!("区域{n}"), // 默认名称“区域N”
            rx1: base.rx1 + 30.0, // 左边界右移 30px
            ry1: base.ry1 + 30.0, // 上边界下移 30px
            rx2: base.rx2 + 30.0, // 右边界右移 30px
            ry2: base.ry2 + 30.0, // 下边界下移 30px
            cols: base.cols, // 继承列数
            rows: base.rows, // 继承行数
            cell_w: base.cell_w, // 继承单格宽
            cell_h: base.cell_h, // 继承单格高
            origin: base.origin, // 继承落点基准
            locked: false, // 新区域默认不锁定便于立即调整
            link_left: None, // 无左链接
            link_right: None, // 无右链接
            link_up: None, // 无上链接
            link_down: None, // 无下链接
        };
        if img_size.is_some() {
            nr.normalize_rect(img_size); // 有截图时限制新区域不超出图片边界
        }
        nr.auto_fill_cell_size(); // 自动填补单格尺寸
        lay.regions.push(nr); // 追加至区域列表
        self.cur = lay.regions.len() - 1; // 选中新建区域
        self.cell_index = 0; // 重置格子下标
        self.sync_region_buffers(); // 同步输入框
        self.refresh_overlay(); // 刷新覆盖层
    }

    /// 复制当前区域并偏移 20px，清空跨区链接后追加并选中
    pub fn dup_region(&mut self) {
        let cur = self.cur; // 当前区域下标
        let lay = self.cur_layout_mut(); // 可变借用当前界面
        let base = lay.regions[cur.min(lay.regions.len() - 1)].clone(); // 克隆当前区域
        let mut nr = base; // 构造副本
        nr.name = format!("{} 副本", nr.name); // 名称加“ 副本”
        nr.rx1 += 20.0; // X 偏移 20px
        nr.ry1 += 20.0; // Y 偏移 20px
        nr.rx2 += 20.0; // 右边界同步偏移
        nr.ry2 += 20.0; // 下边界同步偏移
        nr.link_left = None; // 清空左向链接
        nr.link_right = None; // 清空右向链接
        nr.link_up = None; // 清空上向链接
        nr.link_down = None; // 清空下向链接
        lay.regions.push(nr); // 加入区域列表
        self.cur = lay.regions.len() - 1; // 切换焦点至副本
        self.cell_index = 0; // 重置焦点格
        self.sync_region_buffers(); // 同步输入框
        self.refresh_overlay(); // 刷新覆盖层
    }

    /// 删除指定下标的区域（至少保留 1 个区域），并自动修正其余区域的跨区链接下标
    pub fn del_region_at(&mut self, idx: usize) {
        let n = self.cur_layout().regions.len(); // 区域总数
        if n <= 1 {
            // 仅剩一个区域时弹窗提醒不能删除
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "keep_one_region"),
            );
            return;
        }
        if idx >= n {
            return; // 越界保护
        }
        let lay = self.cur_layout_mut(); // 可变借用当前界面
        lay.regions.remove(idx); // 移除目标区域
        fix_region_links(&mut lay.regions, Some(idx)); // 清理指向被删区域的链接并前移大于 idx 的引用下标
        let new_len = lay.regions.len(); // 删除后的剩余长度
        if self.cur > idx {
            self.cur -= 1; // 当前选中项位于被删项之后，下标左移一位
        } else if self.cur == idx {
            self.cur = idx.min(new_len - 1); // 删掉当前项时停留在相邻位置
        }
        self.cur = self.cur.min(new_len - 1); // 二次钳制确保合法
        self.cell_index = 0; // 重置焦点格
        self.sync_region_buffers(); // 同步行列输入框
        self.refresh_overlay(); // 刷新覆盖层
    }

    /// 根据当前填写的单格宽高 × 行列数，反推并重设区域右下角坐标
    pub fn resize_region_from_cells(&mut self) {
        if self.region_is_locked() {
            // 区域被锁定时弹窗提示
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "region_locked_resize_dot"),
            );
            return;
        }
        let img_size = self.img_size(); // 读取截图尺寸
        let r = self.cur_region_mut(); // 可变借用当前区域
        let cw = parse_pos_float(&r.cell_w); // 解析正数单格宽度
        let ch = parse_pos_float(&r.cell_h); // 解析正数单格高度
        match (cw, ch) {
            (Some(w), Some(h)) => {
                r.rx2 = r.rx1 + w * r.cols.max(1) as f64; // 计算新右边界
                r.ry2 = r.ry1 + h * r.rows.max(1) as f64; // 计算新下边界
                r.normalize_rect(img_size); // 边界裁剪并规范化
                self.refresh_overlay(); // 刷新覆盖层
            }
            _ => {
                // 单格宽高无效时弹窗提示用户填写合法正数
                self.show_alert(tr(self.ui_lang, "tip"), tr(self.ui_lang, "need_cell_wh"));
            }
        }
    }

    /// 键盘微调区域位置或宽高（仅在未开启鼠标步进且区域未锁定时生效）
    pub fn edit_nudge(&mut self, dx: f64, dy: f64, dw: f64, dh: f64) {
        if self.mouse_on {
            return; // 鼠标步进运行中忽略编辑微调
        }
        if self.region_is_locked() {
            self.status_text = tr(self.ui_lang, "region_locked_resize").to_string(); // 状态栏提示已锁定
            return;
        }
        let img_size = self.img_size(); // 读取原图边界
        let r = self.cur_region_mut(); // 可变借用当前区域
        r.rx1 += dx; // 调整左边界
        r.ry1 += dy; // 调整上边界
        r.rx2 += dx + dw; // 调整右边界（平移 + 宽度增量）
        r.ry2 += dy + dh; // 调整下边界（平移 + 高度增量）
        r.normalize_rect(img_size); // 规范化坐标
        self.refresh_overlay(); // 刷新屏幕覆盖层
    }

    /// 键盘四边等量外扩或内缩当前区域（`[`/`]`/`{`/`}` 快捷键）
    pub fn edit_inflate(&mut self, amount: f64) {
        if self.mouse_on {
            return; // 鼠标步进运行中跳过
        }
        if self.region_is_locked() {
            self.status_text = tr(self.ui_lang, "region_locked_resize").to_string(); // 提示已锁定
            return;
        }
        let img_size = self.img_size(); // 获取原图尺寸
        let r = self.cur_region_mut(); // 可变借用当前区域
        r.rx1 -= amount; // 左边界外扩
        r.ry1 -= amount; // 上边界外扩
        r.rx2 += amount; // 右边界外扩
        r.ry2 += amount; // 下边界外扩
        r.normalize_rect(img_size); // 规范化边界
        self.refresh_overlay(); // 同步更新覆盖层
    }

    /// 打开指定源区域的“双向链接到其他区域”选择对话框
    pub fn open_link_dialog(&mut self, src_idx: usize) {
        let n = self.cur_layout().regions.len(); // 区域总数
        if n < 2 {
            // 少于 2 个区域无法建立链接
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "need_two_regions"),
            );
            return;
        }
        if src_idx >= n {
            return; // 索引越界保护
        }
        // 过滤出除自身以外的全部目标区域索引
        let choices: Vec<usize> = (0..n).filter(|&i| i != src_idx).collect();
        self.link_dlg = Some(LinkDialogState {
            src_idx, // 源区域下标
            choices, // 候选目标列表
            selected_choice: 0, // 默认选中第一个候选
        });
    }

    /// 按两区域的相对中心位置自动判定方向并建立双向跨区链接，同时开启跨区开关
    pub fn apply_region_link(&mut self, src_idx: usize, dst_idx: usize) {
        let lay = self.cur_layout_mut(); // 可变借用当前界面
        if let Some((dir, old)) = link_regions_auto(&mut lay.regions, src_idx, dst_idx) {
            let a_name = lay.regions[src_idx].name.clone(); // 源区域名
            let b_name = lay.regions[dst_idx].name.clone(); // 目标区域名
            let dname = dir.zh_label(); // 方向中文名（左/右/上/下）
            let mut tip = format!("已双向链接：{a_name} —{dname}→ {b_name}"); // 拼接状态反馈
            // 若该方向原本已有其他链接被覆盖，追加覆盖说明
            if let Some(old_i) = old {
                if old_i != dst_idx {
                    let old_name = lay
                        .regions
                        .get(old_i)
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| old_i.to_string());
                    tip.push_str(&format!("（覆盖原链接→{old_name}）"));
                }
            }
            self.cross_region = true; // 自动打开跨区跳转功能
            tip.push_str(&format!("（{dname}向跨区已开）")); // 追加跨区开启提示
            self.status_text = tip; // 更新状态栏
        }
    }

    /// 清除指定区域与所有其他区域之间的双向链接
    pub fn clear_links_at(&mut self, idx: usize) {
        let lay = self.cur_layout_mut(); // 可变借用当前界面
        if idx >= lay.regions.len() {
            return; // 越界保护
        }
        let name = lay.regions[idx].name.clone(); // 区域名
        clear_region_links(&mut lay.regions, idx); // 清除正反向引用
        self.status_text = tr_fmt(self.ui_lang, "link_cleared", &[("name", &name)]); // 状态栏提示
    }

    /// 打开指定界面的特征色点采样与配置窗口
    pub fn open_feature_points(&mut self, idx: usize) {
        if idx >= self.layouts.len() {
            return; // 越界保护
        }
        let pts = self.layouts[idx].feature_points.clone(); // 复制已有特征色点列表
        let tol = pts.first().map(|p| p.tol).unwrap_or(15); // 默认采用首个点容差或 15
        // 未载入截图时在窗口内提前给出红色提醒
        let hint = if self.image.is_none() {
            tr(self.ui_lang, "fp_no_img").to_string()
        } else {
            String::new()
        };
        let hint_color = if self.image.is_none() {
            egui::Color32::from_rgb(0xC6, 0x28, 0x28) // 缺图提示：红色
        } else {
            egui::Color32::from_rgb(0x15, 0x65, 0xC0) // 默认提示：蓝色
        };
        self.feature_dlg = Some(FeatureDialogState {
            layout_idx: idx, // 目标界面下标
            points: pts, // 特征点编辑副本
            tol_buf: tol.to_string(), // 容差输入文本
            selected: None, // 初始无选中行
            pick_on: false, // 初始未开启画布取色
            hint, // 提示文案
            hint_color, // 提示颜色
        });
    }

    /// 一键清空指定界面的全部特征色点并保存配置
    pub fn clear_feature_points(&mut self, idx: usize) {
        if idx >= self.layouts.len() {
            return; // 越界保护
        }
        let name = self.layouts[idx].name.clone(); // 界面名
        if self.layouts[idx].feature_points.is_empty() {
            self.status_text = tr_fmt(self.ui_lang, "fp_none", &[("name", &name)]); // 本身无色点提示
            return;
        }
        self.layouts[idx].feature_points.clear(); // 清空特征色点数组
        self.save_active_profile(); // 保存到配置文件
        self.status_text = tr_fmt(self.ui_lang, "fp_cleared_status", &[("name", &name)]); // 状态栏反馈
        self.mark_worker_dirty(); // 同步后台特征检测线程
    }

    /// 打开全部快捷键编辑对话框并拷贝当前键位配置作为编辑副本
    pub fn open_hotkey_dialog(&mut self) {
        self.hotkey_dlg = Some(HotkeyDialogState {
            keys: self.hotkeys.clone(), // 拷贝动作快捷键映射
            layout_keys: self.layouts.iter().map(|l| l.switch_key.clone()).collect(), // 拷贝各界面直达键
            waiting: None, // 初始不在等待按键态
            hint: String::new(), // 初始提示为空
        });
    }

    /// 弹出系统文件选择框以加载本地背包截图文件
    pub fn load_image_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("选择背包截图") // 对话框标题
            .add_filter("图片", &["png", "jpg", "jpeg", "bmp", "webp"]) // 支持的常见图片格式
            .pick_file(); // 阻塞弹出原生文件选择器
        let Some(path) = picked else {
            return; // 用户取消选择
        };
        match image::open(&path) {
            Ok(im) => {
                let rgb = im.to_rgb8(); // 统一转为 8-bit RGB 图像
                self.set_image(rgb); // 写入画布并递增纹理版本号
                let fname = path
                    .file_name() // 提取文件名
                    .and_then(|s| s.to_str()) // 转为 UTF-8 字符串
                    .unwrap_or("image") // 无法解码时的兜底名
                    .to_string();
                self.status_text = fname; // 状态栏显示已载入文件名
            }
            Err(e) => {
                // 图片读取或解码失败时弹窗报错
                let msg = tr_fmt(self.ui_lang, "open_fail", &[("e", &e.to_string())]);
                self.show_alert(tr(self.ui_lang, "open_title"), msg);
            }
        }
    }

    /// 从系统剪贴板读取位图作为当前背包截图
    pub fn paste_clipboard_image(&mut self) {
        match platform::grab_clipboard_image() {
            Ok(Some(rgb)) => {
                self.set_image(rgb); // 更新画布图像
                self.status_text = tr(self.ui_lang, "from_clipboard").to_string(); // 状态栏提示来源为剪贴板
            }
            Ok(None) => {
                // 剪贴板中没有图片数据时弹窗提示
                self.show_alert(
                    tr(self.ui_lang, "clip_title"),
                    tr(self.ui_lang, "clip_empty"),
                );
            }
            Err(_) => {
                // 访问剪贴板失败时弹窗报错
                self.show_alert(
                    tr(self.ui_lang, "clip_title"),
                    tr(self.ui_lang, "clip_fail"),
                );
            }
        }
    }

    /// 替换当前背包截图，清空旧 GPU 纹理缓存并递增版本号以触发重新上传
    pub fn set_image(&mut self, rgb: RgbImage) {
        self.image = Some(rgb); // 存入新图像
        self.texture = None; // 丢弃旧纹理句柄
        self.image_version = self.image_version.wrapping_add(1); // 版本号回绕自增
        self.refresh_overlay(); // 若覆盖层开启则按新图比例更新
        self.mark_worker_dirty(); // 同步新截图尺寸给后台线程
    }

    /// 将当前已载入截图的实际像素宽高一键设为当前界面的目标分辨率
    pub fn use_image_resolution(&mut self) {
        let Some((w, h)) = self.img_size() else {
            // 尚未载入截图时弹窗提醒
            self.show_alert(
                tr(self.ui_lang, "tip"),
                tr(self.ui_lang, "need_screenshot"),
            );
            return;
        };
        let lay = self.cur_layout_mut(); // 可变借用当前界面
        lay.res_w = w.to_string(); // 写入宽度文本
        lay.res_h = h.to_string(); // 写入高度文本
        self.refresh_overlay(); // 更新覆盖层坐标映射
        self.mark_worker_dirty(); // 通知后台线程同步
    }

    /// 进入主界面的快捷按键捕获模式（底部栏键帽或界面列表热键）
    pub fn begin_capture(&mut self, target: CaptureTarget) {
        self.capturing = Some(target); // 设置捕获目标
        self.capture_started = Instant::now(); // 重置闪烁动画起始时间
        self.capture_feedback = None; // 清除上一次反馈提示
        self.status_text = tr(self.ui_lang, "capture_status").to_string(); // 状态栏提示正在等待按键
        self.mark_worker_dirty(); // 通知后台暂停全局热键触发
    }

    /// 取消当前按键捕获模式并展示取消反馈
    pub fn cancel_capture(&mut self) {
        if self.capturing.is_none() {
            return; // 未在捕获态无需处理
        }
        self.capturing = None; // 清除捕获目标
        let msg = tr(self.ui_lang, "capture_cancelled").to_string(); // 取消文案
        self.capture_feedback = Some((false, msg.clone(), Instant::now())); // 显示 1.6 秒灰色取消反馈
        self.status_text = msg; // 同步状态栏
        self.mark_worker_dirty(); // 恢复后台热键监听
    }

    /// 完成一次按键捕获：处理 Esc 取消、Backspace/Delete 清空绑定或写入新按键并落盘
    pub fn complete_capture_key(&mut self, raw_sym: &str) {
        let Some(target) = self.capturing.clone() else {
            return; // 非捕获态直接忽略
        };
        let sym = norm_keysym(raw_sym); // 规范化为统一小写键名
        if sym == "escape" {
            self.cancel_capture(); // 按 Esc 取消捕获
            return;
        }
        // 按 Backspace 或 Delete 表示清空该项热键绑定
        let bound_sym = if sym == "backspace" || sym == "delete" {
            String::new()
        } else {
            sym
        };

        // 按捕获目标类型写回对应配置并保存
        match &target {
            CaptureTarget::Hotkey(act) => {
                self.hotkeys.insert(act.clone(), bound_sym.clone()); // 更新动作热键
                self.save_active_profile(); // 自动保存配置
            }
            CaptureTarget::Layout(idx) => {
                if *idx < self.layouts.len() {
                    self.layouts[*idx].switch_key = bound_sym.clone(); // 更新界面直达切换热键
                    self.save_active_profile(); // 自动保存配置
                }
            }
        }

        // 生成反馈显示文本（空键位显示“已清空”，否则显示美化键名）
        let shown = if bound_sym.is_empty() {
            tr(self.ui_lang, "capture_empty").to_string()
        } else {
            pretty_key(&bound_sym)
        };
        let msg = tr_fmt(self.ui_lang, "capture_set", &[("key", &shown)]); // 格式化绑定成功提示
        self.capturing = None; // 退出捕获态
        self.capture_feedback = Some((true, msg.clone(), Instant::now())); // 记录绿色成功反馈
        self.recently_bound = Some((target, Instant::now())); // 记录刚绑定目标用于绿色高亮
        self.status_text = msg; // 更新状态栏
        self.mark_worker_dirty(); // 通知后台热键线程刷新映射
    }

    /// 组装当前可序列化的完整配置文件载荷 ProfileConfig
    pub fn profile_payload(&self) -> ProfileConfig {
        ProfileConfig {
            layouts: self.layouts.clone(), // 克隆所有界面配置
            hotkeys: self.hotkeys.clone(), // 克隆快捷键映射
            cross_region: self.cross_region, // 跨区导航标志
        }
    }

    /// 将当前内存中的配置保存到磁盘上对应的 active_config JSON 文件
    pub fn save_active_profile(&mut self) {
        let payload = self.profile_payload(); // 生成序列化载荷
        if config::save_profile(&self.app_dir, &self.active_config, &payload).is_ok() {
            self.config_names = config::list_config_names(&self.app_dir); // 刷新配置文件清单
            self.config_combo_selected = self.active_config.clone(); // 同步下拉框显示
            self.status_text = tr_fmt(
                self.ui_lang,
                "saved_config", // 状态栏提示已保存
                &[("name", &self.active_config)],
            );
        }
    }

    /// 将当前配置格式化为美化 JSON 字符串并复制到系统剪贴板
    pub fn copy_json_to_clipboard(&mut self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.profile_payload()) {
            let _ = platform::copy_text_to_clipboard(&text); // 写入剪贴板
            self.status_text = tr(self.ui_lang, "copied").to_string(); // 状态栏提示已复制
        }
    }

    /// 弹出系统保存对话框将当前配置导出为独立的 JSON 文件
    pub fn export_json_dialog(&mut self) {
        let default_name = format!("{}.json", self.active_config); // 默认建议文件名
        let picked = rfd::FileDialog::new()
            .set_file_name(&default_name) // 预填默认文件名
            .add_filter("JSON", &["json"]) // 过滤扩展名
            .save_file(); // 弹出原生保存对话框
        let Some(path) = picked else {
            return; // 用户取消
        };
        if let Ok(text) = serde_json::to_string_pretty(&self.profile_payload()) {
            if std::fs::write(&path, text).is_ok() {
                let fname = path
                    .file_name() // 提取导出文件名
                    .and_then(|s| s.to_str())
                    .unwrap_or("config.json")
                    .to_string();
                self.status_text = tr_fmt(self.ui_lang, "saved_file", &[("name", &fname)]); // 状态栏反馈
            }
        }
    }

    /// 从磁盘加载并切换到指定名称的游戏配置文件，更新 active_config.json 与全部运行时状态
    pub fn switch_to_config(&mut self, name: &str) {
        let safe = config::safe_config_name(name); // 清洗非法字符
        match config::load_profile(&self.app_dir, &safe) {
            Ok(profile) => {
                self.active_config = safe.clone(); // 更新当前配置名
                self.layouts = profile.layouts; // 替换界面列表
                self.layout_i = 0; // 重置当前界面下标
                self.cur = 0; // 重置当前区域下标
                self.cell_index = 0; // 重置焦点格下标
                self.hotkeys = profile.hotkeys; // 替换快捷键映射
                self.cross_region = profile.cross_region; // 替换跨区标志
                config::write_active_config_name(&self.app_dir, &safe); // 持久化活动配置名
                self.config_names = config::list_config_names(&self.app_dir); // 刷新配置下拉清单
                self.config_combo_selected = safe.clone(); // 同步下拉框当前值
                self.sync_region_buffers(); // 同步行列输入框
                self.refresh_overlay(); // 重绘透明覆盖层
                self.mark_worker_dirty(); // 同步后台线程状态
                self.status_text = tr_fmt(self.ui_lang, "cfg_switched", &[("name", &safe)]); // 提示切换成功
            }
            Err(e) => {
                // 读取或解析失败时弹窗报错
                let msg = tr_fmt(self.ui_lang, "cfg_read_fail", &[("e", &e)]);
                self.show_alert(tr(self.ui_lang, "error"), msg);
            }
        }
    }

    /// 创建包含单个默认“背包”界面的全新配置文件并自动切换过去
    pub fn create_new_config_file(&mut self, name: &str) {
        let safe = config::safe_config_name(name); // 规范化配置名
        let payload = ProfileConfig {
            layouts: vec![Layout {
                name: "背包".to_string(), // 默认初始界面名
                switch_key: String::new(), // 初始无切换键
                res_w: "1920".to_string(), // 默认宽 1920
                res_h: "1080".to_string(), // 默认高 1080
                regions: vec![Region::default()], // 默认单个区域
                feature_points: Vec::new(), // 空特征点列表
            }],
            hotkeys: default_hotkeys(), // 初始化默认热键表
            cross_region: false, // 默认关闭跨区跳转
        };
        match config::save_profile(&self.app_dir, &safe, &payload) {
            Ok(()) => self.switch_to_config(&safe), // 创建成功后立刻切换至新配置
            Err(e) => {
                let msg = tr_fmt(self.ui_lang, "cfg_create_fail", &[("e", &e)]);
                self.show_alert(tr(self.ui_lang, "error"), msg); // 写入失败提示
            }
        }
    }

    /// 将当前配置以新名称另存为并设为当前活动配置
    pub fn perform_save_as(&mut self, name: &str) {
        let safe = config::safe_config_name(name); // 规范化文件名
        self.active_config = safe.clone(); // 更新活动配置名
        let payload = self.profile_payload(); // 构造配置载荷
        match config::save_profile(&self.app_dir, &safe, &payload) {
            Ok(()) => {
                self.config_names = config::list_config_names(&self.app_dir); // 刷新下拉清单
                self.config_combo_selected = safe.clone(); // 同步下拉框
                self.status_text = tr_fmt(self.ui_lang, "cfg_saved_as", &[("name", &safe)]); // 提示另存为成功
            }
            Err(e) => {
                let msg = tr_fmt(self.ui_lang, "cfg_save_fail", &[("e", &e)]);
                self.show_alert(tr(self.ui_lang, "error"), msg); // 写入失败弹窗
            }
        }
    }

    /// 删除指定配置文件并自动切换到剩余列表中的第一个配置
    pub fn perform_delete_config(&mut self, name: &str) {
        match config::delete_profile(&self.app_dir, name) {
            Ok(()) => {
                let remain = config::list_config_names(&self.app_dir); // 获取剩余配置列表
                self.config_names = remain.clone(); // 更新下拉框数据源
                if let Some(first) = remain.first() {
                    self.switch_to_config(first); // 切回第一个可用配置
                }
            }
            Err(e) => {
                let msg = tr_fmt(self.ui_lang, "cfg_del_fail", &[("e", &e)]);
                self.show_alert(tr(self.ui_lang, "error"), msg); // 删除失败报错
            }
        }
    }

    // ----- 网格导航与系统光标定位 -----

    /// 将系统鼠标光标精准移动至当前选中区域、当前焦点格子对应的屏幕像素坐标
    pub fn move_to_current(&mut self) {
        let img_size = self.img_size(); // 读取截图尺寸用于分辨率缩放换算
        let (next_idx, sx, sy, lay_name, reg_name) = {
            let lay = self.cur_layout(); // 当前界面
            let reg = self.cur_region(); // 当前区域
            let res = compute_region(reg); // 计算区域全部格点坐标
            if res.points.is_empty() {
                return; // 无格点直接返回
            }
            let idx = self.cell_index % res.points.len(); // 模运算规范格子索引
            let pt = res.points[idx]; // 取出目标格点的原图坐标 [x, y]
            let (sx, sy) = lay.image_to_screen(pt[0], pt[1], img_size); // 换算为目标屏幕像素坐标
            (idx, sx, sy, lay.name.clone(), res.name) // 返回所需字段释放借用
        };
        self.cell_index = next_idx; // 回写规范化后的格子索引
        platform::send_cursor(sx, sy); // 调用平台 API 将鼠标移动到 (sx, sy)
        self.status_text = format!(
            "{lay_name}/{reg_name}  #{}  屏({sx},{sy})", // 状态栏展示当前落点与屏幕坐标
            self.cell_index
        );
        if !self.mouse_on && self.overlay_on {
            self.overlay.pin_top(); // 非激活预览状态下保持覆盖层置顶
        }
    }

    /// 按方向增量 (dcol, drow) 步进格子，支持跨区自动跳转并移动系统光标
    pub fn step_cell(&mut self, dcol: isize, drow: isize) {
        let outcome = step_navigation(
            &self.cur_layout().regions, // 当前界面的所有区域
            self.cur, // 当前区域下标
            self.cell_index, // 当前格子下标
            self.cross_region, // 是否允许跨区
            dcol, // 列步进增量
            drow, // 行步进增量
        );
        match outcome {
            StepOutcome::Moved {
                region_idx, // 移动后的目标区域下标
                cell_index, // 移动后的目标格子下标
                switched_region, // 是否发生了跨区切换
            } => {
                self.cur = region_idx; // 更新当前区域
                self.cell_index = cell_index; // 更新当前格子
                if switched_region {
                    self.sync_region_buffers(); // 跨区后同步左侧行列输入框
                    self.refresh_overlay(); // 刷新覆盖层高亮新区域
                }
                self.move_to_current(); // 移动鼠标到新格点
            }
            StepOutcome::BlockedAtEdge | StepOutcome::Empty => {} // 边缘阻挡或空区域不做移动
        }
    }

    /// 分发并执行命名热键动作（含按动作类型的防抖节流与激活态门控）
    pub fn dispatch_action(&mut self, act: &str) {
        let now = Instant::now(); // 当前时刻
        // 格内导航类动作采用 28ms 极短冷却以支持丝滑连按，开关/切界面类采用 180ms 防误触
        let gap = if is_cell_like_action(act) {
            Duration::from_millis(28)
        } else {
            Duration::from_millis(180)
        };
        if let Some(prev) = self.last_action_fire.get(act) {
            if now.duration_since(*prev) < gap {
                return; // 冷却期内忽略重复触发
            }
        }
        self.last_action_fire.insert(act.to_string(), now); // 记录本次触发时刻

        // 始终允许执行的全局控制类动作（无论 mouse_on 是否开启）
        match act {
            "toggle_mouse" => {
                self.toggle_active(); // 切换启用/关闭鼠标步进
                return;
            }
            "toggle_overlay" => {
                self.toggle_overlay(); // 切换覆盖层显隐
                return;
            }
            "toggle_global_lock" => {
                self.toggle_global_lock(); // 切换全局锁定
                return;
            }
            "prev_layout" => {
                self.switch_layout_delta(-1); // 上一个界面
                return;
            }
            "next_layout" => {
                self.switch_layout_delta(1); // 下一个界面
                return;
            }
            _ => {}
        }

        // 以下格子移动与切区动作仅在鼠标步进激活时生效
        if !self.mouse_on {
            return;
        }

        match act {
            "cell_right" => self.step_cell(1, 0), // 向右一格
            "cell_left" => self.step_cell(-1, 0), // 向左一格
            "cell_down" => self.step_cell(0, 1), // 向下一格
            "cell_up" => self.step_cell(0, -1), // 向上一格
            "next_region" => {
                self.select_region_delta(1); // 切换下一区域
                self.move_to_current(); // 光标落到新区域首格
            }
            "prev_region" => {
                self.select_region_delta(-1); // 切换上一区域
                self.move_to_current(); // 光标落到新区域首格
            }
            "cell_again" => {
                self.move_to_current(); // 重新将鼠标拉回当前格位置
            }
            "cell_home" => {
                self.cell_index = 0; // 回到当前区域第 0 格
                self.move_to_current(); // 移动鼠标至第 0 格
            }
            _ => {} // 忽略未知动作名
        }
    }

    /// 非阻塞排空后台工作线程投递的事件队列并逐条处理
    fn drain_worker_events(&mut self) {
        while let Ok(ev) = self.worker_rx.try_recv() {
            match ev {
                WorkerEvent::Action(act) => self.dispatch_action(&act), // 执行热键动作
                WorkerEvent::SwitchLayout(idx) => {
                    if idx < self.layouts.len() {
                        self.switch_layout(idx); // 响应界面专属热键切换
                    }
                }
                WorkerEvent::FeatureSwitchLayout(idx) => {
                    // 特征色点自动识别命中其他界面时切换并提示状态
                    if idx < self.layouts.len() && idx != self.layout_i {
                        let name = self.layouts[idx].name.clone(); // 命中的界面名
                        self.switch_layout(idx); // 自动切换界面
                        self.status_text = tr_fmt(self.ui_lang, "fp_match", &[("name", &name)]); // 提示自动识别命中
                    }
                }
            }
        }
    }

    /// 处理主窗口内的键盘输入：按键捕获、Esc 退出取色、快捷键对话框监听、Ctrl+方向键/方括号微调区域
    fn handle_keyboard_input(&mut self, ctx: &egui::Context) {
        // 1. 主界面按键捕获模式（底部栏或界面列表热键）
        if self.capturing.is_some() {
            // 右键点击窗口任意位置均可取消按键捕获
            if ctx.input(|i| i.pointer.secondary_clicked()) {
                self.cancel_capture();
                return;
            }
            // 在 Windows 上优先轮询小键盘数字键 VK 0x60..=0x69，确保与主键盘数字键精确区分
            if platform::IS_WINDOWS {
                for vk in 0x60u16..=0x69u16 {
                    if platform::is_vk_down(vk) {
                        if let Some(sym) = vk_to_keysym(vk) {
                            self.complete_capture_key(&sym); // 绑定小键盘键名
                            return;
                        }
                    }
                }
            }
            // 读取 egui 本帧收到的首个按下键盘事件
            let pressed = ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Key {
                        key, pressed: true, ..
                    } = ev
                    {
                        if let Some(sym) = egui_key_to_keysym(*key) {
                            return Some(sym.to_string()); // 转换为标准 keysym
                        }
                    }
                }
                None
            });
            if let Some(sym) = pressed {
                self.complete_capture_key(&sym); // 完成绑定
            }
            return; // 捕获期间吞掉后续键盘处理
        }

        // 2. 特征点取色模式下按 Esc 键立即退出取色状态
        if let Some(ref mut dlg) = self.feature_dlg {
            if dlg.pick_on && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                dlg.pick_on = false; // 关闭取色开关
                dlg.hint = tr(self.ui_lang, "fp_stopped").to_string(); // 显示已停止取色
                dlg.hint_color = egui::Color32::from_rgb(0x66, 0x66, 0x66); // 灰色提示
                return;
            }
        }

        // 3. “全部快捷键”设置对话框内的按键监听逻辑
        if let Some(ref mut hdlg) = self.hotkey_dlg {
            if hdlg.waiting.is_some() {
                let mut sym_found: Option<String> = None; // 捕获到的键名
                // Windows 下优先识别小键盘数字键
                if platform::IS_WINDOWS {
                    for vk in 0x60u16..=0x69u16 {
                        if platform::is_vk_down(vk) {
                            sym_found = vk_to_keysym(vk);
                            break;
                        }
                    }
                }
                // 否则从 egui 键盘事件中提取按下的按键
                if sym_found.is_none() {
                    sym_found = ctx.input(|i| {
                        for ev in &i.events {
                            if let egui::Event::Key {
                                key, pressed: true, ..
                            } = ev
                            {
                                if let Some(sym) = egui_key_to_keysym(*key) {
                                    return Some(sym.to_string());
                                }
                            }
                        }
                        None
                    });
                }
                // 将捕获到的键名写入对话框临时状态
                if let Some(sym) = sym_found {
                    let sym = norm_keysym(&sym); // 规范化键名
                    if sym == "escape" {
                        hdlg.waiting = None; // Esc 取消监听
                        hdlg.hint.clear(); // 清空提示
                    } else {
                        // Backspace / Delete 清空键位，其他键写入对应项
                        let val = if sym == "backspace" || sym == "delete" {
                            String::new()
                        } else {
                            sym
                        };
                        match hdlg.waiting.take() {
                            Some(CaptureTarget::Hotkey(act)) => {
                                hdlg.keys.insert(act, val); // 更新临时功能键映射
                            }
                            Some(CaptureTarget::Layout(idx)) => {
                                if idx < hdlg.layout_keys.len() {
                                    hdlg.layout_keys[idx] = val; // 更新临时界面热键
                                }
                            }
                            None => {}
                        }
                        hdlg.hint.clear(); // 清空监听提示
                    }
                }
                return; // 对话框监听期间拦截其他快捷键
            }
        }

        // 4. 当无模态框且无文本框获取焦点时，支持快捷键微调当前区域尺寸
        if self.modal.is_some() || ctx.wants_keyboard_input() {
            return;
        }

        // 一次性读取修饰键状态与本帧输入事件
        let (mods, events) = ctx.input(|i| (i.modifiers, i.events.clone()));
        for ev in events {
            match ev {
                // Ctrl + 方向键调整区域宽/高（同时按 Shift 步进 10px，否则 1px）
                egui::Event::Key {
                    key, pressed: true, ..
                } if mods.ctrl => {
                    let step = if mods.shift { 10.0 } else { 1.0 }; // 步进像素值
                    match key {
                        egui::Key::ArrowLeft => self.edit_nudge(0.0, 0.0, -step, 0.0), // 缩窄
                        egui::Key::ArrowRight => self.edit_nudge(0.0, 0.0, step, 0.0), // 加宽
                        egui::Key::ArrowUp => self.edit_nudge(0.0, 0.0, 0.0, -step), // 减高
                        egui::Key::ArrowDown => self.edit_nudge(0.0, 0.0, 0.0, step), // 增高
                        _ => {}
                    }
                }
                // `[`/`]`/`{`/`}` 四边同步缩放区域（±2px / ±10px）
                egui::Event::Text(txt) => match txt.as_str() {
                    "[" => self.edit_inflate(-2.0), // 四边内缩 2px
                    "]" => self.edit_inflate(2.0), // 四边外扩 2px
                    "{" => self.edit_inflate(-10.0), // 四边内缩 10px
                    "}" => self.edit_inflate(10.0), // 四边外扩 10px
                    _ => {}
                },
                _ => {} // 忽略其他事件
            }
        }
    }
}

/// 实现 eframe::App 特征：驱动每帧 UI 渲染、事件消费与程序退出清理
impl eframe::App for BagbuddyApp {
    /// 主渲染帧回调：处理后台事件、键盘输入、定时器驱动与各面板绘制
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_worker_events(); // 先消费后台热键与特征色点检测事件
        self.handle_keyboard_input(ctx); // 再处理主窗口按键捕获与微调快捷键

        // 1.6 秒后自动清除短暂的按键绑定反馈文案；期间定时触发重绘保证按时消失
        if let Some((_, _, ts)) = &self.capture_feedback {
            if ts.elapsed() > Duration::from_millis(1600) {
                self.capture_feedback = None; // 超时清除反馈
            } else {
                ctx.request_repaint_after(Duration::from_millis(100)); // 100ms 后复查
            }
        }
        // 1.6 秒后自动取消刚绑定键帽的绿色高亮
        if let Some((_, ts)) = &self.recently_bound {
            if ts.elapsed() > Duration::from_millis(1600) {
                self.recently_bound = None;
            }
        }
        // 捕获按键期间每 280ms 重绘一次，保持橙色胶囊闪烁动画流畅
        if self.capturing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(280));
        }

        // 先放置底部控制栏（保证其跨越整个窗口底部宽度）
        egui::TopBottomPanel::bottom("bottom_bar")
            .resizable(false) // 固定高度不可拖拽
            .frame(
                egui::Frame::side_top_panel(&ctx.style()) // 复用主题面板样式
                    .inner_margin(egui::Margin::symmetric(10, 8)), // 水平 10px、垂直 8px 内边距
            )
            .show(ctx, |ui| {
                ui::bottom_bar::render(self, ui); // 渲染底部三列工具栏
            });

        // 再放置左侧固定宽度（320px）滚动配置面板
        egui::SidePanel::left("left_panel")
            .exact_width(320.0) // 精确锁定宽度 320px
            .resizable(false) // 禁止横向拉伸
            .frame(
                egui::Frame::side_top_panel(&ctx.style()) // 复用主题面板样式
                    .inner_margin(egui::Margin::symmetric(8, 6)), // 水平 8px、垂直 6px 内边距
            )
            .show(ctx, |ui| {
                ui::left_panel::render(self, ui); // 渲染左侧配置栏
            });

        // 最后使用剩余全部中央区域渲染深色背包画布
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(0x1E, 0x1E, 0x1E))) // 深灰画布背景
            .show(ctx, |ui| {
                ui::canvas::render(self, ctx, ui); // 渲染截图与区域交互画布
            });

        // 叠加渲染全部浮动对话框与居中模态弹窗
        ui::dialogs::render(self, ctx);

        // 监测 egui 文本框键盘占用状态是否变化，变化时立即同步给后台线程防止输入文字误触热键
        let wants_kb = ctx.wants_keyboard_input();
        if wants_kb != self.ui_wants_keyboard {
            self.ui_wants_keyboard = wants_kb; // 更新缓存值
            self.mark_worker_dirty(); // 标记脏以同步后台
        }

        // 帧末按需刷新状态快照给后台工作线程
        self.flush_worker_sync();
    }

    /// 应用程序退出回调：自动保存当前配置、恢复进程优先级、隐藏覆盖层并优雅停止后台线程
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_active_profile(); // 退出前自动保存当前配置防丢失
        platform::set_process_priority(false); // 恢复系统常规进程优先级
        self.overlay.hide(); // 关闭透明屏幕覆盖层
        if let Some(ref mut w) = self.workers {
            w.stop(); // 发出停止信号并等待后台线程安全退出
        }
    }
}
