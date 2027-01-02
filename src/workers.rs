//! 后台工作线程模块：负责全局热键轮询与屏幕特征点颜色检测。

use crate::keys::{effective_key, is_cell_like_action, vk_of, POLL_HOTKEY_ACTIONS};
use crate::model::Layout;
use crate::platform;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// 后台工作线程向主线程或宿主引擎发送的事件枚举。
#[derive(Debug, Clone)]
pub enum WorkerEvent {
    Action(String),
    SwitchLayout(usize),
    FeatureSwitchLayout(usize),
}

/// 主线程同步给后台工作线程的共享状态快照。
#[derive(Debug, Clone)]
pub struct WorkerSharedState {
    pub layouts: Vec<Layout>,
    pub layout_i: usize,
    pub hotkeys: BTreeMap<String, String>,
    pub mouse_on: bool,
    pub capturing: bool,
    pub img_size: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum WatchKey {
    Action(usize, u16),
    Layout(usize, u16),
}

#[derive(Debug, Clone, Copy)]
enum WatchTarget {
    Action {
        name: &'static str,
        cell_like: bool,
        is_toggle_mouse: bool,
    },
    Layout(usize),
}

#[derive(Debug, Clone, Copy)]
struct WatchEntry {
    key: WatchKey,
    virtual_key: u16,
    target: WatchTarget,
}

/// Precompiled worker snapshot shared behind an `Arc` so hot loops only bump a refcount.
struct CompiledWorkerState {
    shared: WorkerSharedState,
    watch_entries: Vec<WatchEntry>,
    has_features: bool,
}

impl CompiledWorkerState {
    fn from_shared(shared: WorkerSharedState) -> Self {
        let mut watch_entries =
            Vec::with_capacity(POLL_HOTKEY_ACTIONS.len() + shared.layouts.len());
        let mut seen_virtual_keys = HashSet::new();

        for (action_index, &action_name) in POLL_HOTKEY_ACTIONS.iter().enumerate() {
            let virtual_key = vk_of(effective_key(&shared.hotkeys, action_name));
            if virtual_key != 0 && seen_virtual_keys.insert(virtual_key) {
                watch_entries.push(WatchEntry {
                    key: WatchKey::Action(action_index, virtual_key),
                    virtual_key,
                    target: WatchTarget::Action {
                        name: action_name,
                        cell_like: is_cell_like_action(action_name),
                        is_toggle_mouse: action_name == "toggle_mouse",
                    },
                });
            }
        }

        for (layout_index, layout) in shared.layouts.iter().enumerate() {
            let virtual_key = vk_of(&layout.switch_key);
            if virtual_key != 0 && seen_virtual_keys.insert(virtual_key) {
                watch_entries.push(WatchEntry {
                    key: WatchKey::Layout(layout_index, virtual_key),
                    virtual_key,
                    target: WatchTarget::Layout(layout_index),
                });
            }
        }

        let has_features = shared
            .layouts
            .iter()
            .any(|layout| !layout.feature_points.is_empty());
        Self {
            shared,
            watch_entries,
            has_features,
        }
    }
}

/// 后台工作线程组管理器，负责启动、同步状态以及优雅停止所有工作线程。
pub struct BackgroundWorkers {
    stop_flag: Arc<AtomicBool>,
    state: Arc<Mutex<Arc<CompiledWorkerState>>>,
    handles: Vec<JoinHandle<()>>,
}

impl BackgroundWorkers {
    /// 启动后台工作线程组（Windows 下启动热键轮询与特征点检测两个线程），通过 `on_wake` 回调通知宿主唤醒。
    pub fn start(
        initial_state: WorkerSharedState,
        event_sender: Sender<WorkerEvent>,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(Arc::new(CompiledWorkerState::from_shared(
            initial_state,
        ))));
        let mut handles = Vec::new();

        if platform::IS_WINDOWS {
            {
                let stop_flag_clone = Arc::clone(&stop_flag);
                let state_clone = Arc::clone(&state);
                let sender_clone = event_sender.clone();
                let on_wake_clone = Arc::clone(&on_wake);
                handles.push(thread::spawn(move || {
                    poll_keys_loop(stop_flag_clone, state_clone, sender_clone, on_wake_clone);
                }));
            }

            {
                let stop_flag_clone = Arc::clone(&stop_flag);
                let state_clone = Arc::clone(&state);
                let sender_clone = event_sender;
                let on_wake_clone = on_wake;
                handles.push(thread::spawn(move || {
                    feature_detect_loop(stop_flag_clone, state_clone, sender_clone, on_wake_clone);
                }));
            }
        }

        Self {
            stop_flag,
            state,
            handles,
        }
    }

    /// 使用最新的状态快照覆盖后台线程读取的共享状态。
    pub fn sync_state(&self, next_state: WorkerSharedState) {
        let compiled = Arc::new(CompiledWorkerState::from_shared(next_state));
        if let Ok(mut guard) = self.state.lock() {
            *guard = compiled;
        }
    }

    /// 通知所有后台线程退出并阻塞等待它们安全结束。
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for BackgroundWorkers {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 全局热键轮询循环：支持首次按下触发、长按自动连发以及防重入去重。
fn poll_keys_loop(
    stop_flag: Arc<AtomicBool>,
    shared_state: Arc<Mutex<Arc<CompiledWorkerState>>>,
    event_sender: Sender<WorkerEvent>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) {
    let mut key_was_down: HashSet<WatchKey> = HashSet::new();
    let mut next_fire: HashMap<WatchKey, Instant> = HashMap::new();

    while !stop_flag.load(Ordering::Acquire) {
        let snapshot = match shared_state.lock() {
            Ok(guard) => Arc::clone(&guard),
            Err(_) => break,
        };

        if snapshot.shared.capturing {
            key_was_down.clear();
            next_fire.clear();
            thread::sleep(Duration::from_millis(12));
            continue;
        }

        let now = Instant::now();
        for entry in &snapshot.watch_entries {
            let is_down = platform::is_vk_down(entry.virtual_key);
            let was_down = key_was_down.contains(&entry.key);
            let mut should_fire = false;

            let is_cell_like = matches!(
                entry.target,
                WatchTarget::Action {
                    cell_like: true,
                    ..
                }
            );

            if is_down && !was_down {
                key_was_down.insert(entry.key);
                let initial_delay = if is_cell_like {
                    Duration::from_millis(90)
                } else {
                    Duration::from_millis(220)
                };
                next_fire.insert(entry.key, now + initial_delay);
                should_fire = true;
            } else if is_down && was_down {
                if let Some(&next_fire_time) = next_fire.get(&entry.key) {
                    if now >= next_fire_time {
                        let repeat_interval = if is_cell_like {
                            Duration::from_millis(45)
                        } else {
                            Duration::from_millis(120)
                        };
                        next_fire.insert(entry.key, now + repeat_interval);
                        should_fire = true;
                    }
                }
            } else if !is_down && was_down {
                key_was_down.remove(&entry.key);
                next_fire.remove(&entry.key);
            }

            if should_fire {
                let event = match entry.target {
                    WatchTarget::Action {
                        is_toggle_mouse: true,
                        ..
                    } if was_down => continue,
                    WatchTarget::Action { name, .. } => WorkerEvent::Action(name.to_string()),
                    WatchTarget::Layout(layout_index) => WorkerEvent::SwitchLayout(layout_index),
                };
                let _ = event_sender.send(event);
                on_wake();
            }
        }

        thread::sleep(if snapshot.shared.mouse_on {
            Duration::from_millis(3)
        } else {
            Duration::from_millis(12)
        });
    }
}

/// 检查指定背包界面的全部特征点是否都在当前屏幕对应像素的容差范围内。
fn layout_features_match(layout: &Layout, image_size: Option<(u32, u32)>) -> bool {
    if layout.feature_points.is_empty() {
        return false;
    }
    for feature_point in &layout.feature_points {
        let (screen_x, screen_y) =
            layout.image_to_screen(feature_point.x, feature_point.y, image_size);
        let Some(rgb) = platform::sample_screen_rgb(screen_x, screen_y) else {
            return false;
        };
        if !feature_point.matches_rgb(rgb) {
            return false;
        }
    }
    true
}

/// Matches screen pixels against layout feature points; keeps `current_layout_index` when multiple match.
pub(crate) fn match_layout_features(
    layouts: &[Layout],
    current_layout_index: usize,
    image_size: Option<(u32, u32)>,
) -> Option<usize> {
    let mut first_match = None;
    for (layout_index, layout) in layouts.iter().enumerate() {
        if !layout.feature_points.is_empty() && layout_features_match(layout, image_size) {
            if layout_index == current_layout_index {
                return Some(current_layout_index);
            }
            if first_match.is_none() {
                first_match = Some(layout_index);
            }
        }
    }
    first_match
}

/// 屏幕特征点自动检测循环：定期采样匹配并在命中不同界面时发出自动切换事件。
fn feature_detect_loop(
    stop_flag: Arc<AtomicBool>,
    shared_state: Arc<Mutex<Arc<CompiledWorkerState>>>,
    event_sender: Sender<WorkerEvent>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) {
    let mut cooldown_until = Instant::now();

    while !stop_flag.load(Ordering::Acquire) {
        let snapshot = match shared_state.lock() {
            Ok(guard) => Arc::clone(&guard),
            Err(_) => break,
        };
        if snapshot.has_features {
            let now = Instant::now();
            if now >= cooldown_until {
                if let Some(matched_layout_index) = match_layout_features(
                    &snapshot.shared.layouts,
                    snapshot.shared.layout_i,
                    snapshot.shared.img_size,
                ) {
                    if matched_layout_index != snapshot.shared.layout_i {
                        // 1s cooldown prevents rapid layout flapping during screen transitions.
                        cooldown_until = now + Duration::from_secs(1);
                        let _ = event_sender
                            .send(WorkerEvent::FeatureSwitchLayout(matched_layout_index));
                        on_wake();
                    }
                }
            }
            thread::sleep(Duration::from_millis(400));
        } else {
            thread::sleep(Duration::from_secs(1));
        }
    }
}
