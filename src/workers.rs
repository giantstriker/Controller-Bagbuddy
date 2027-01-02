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
    vk: u16,
    target: WatchTarget,
}

/// Precompiled worker snapshot shared behind an `Arc` so hot loops only bump a refcount.
struct CompiledWorkerState {
    shared: WorkerSharedState,
    watch: Vec<WatchEntry>,
    has_features: bool,
}

impl CompiledWorkerState {
    fn from_shared(shared: WorkerSharedState) -> Self {
        let mut watch = Vec::with_capacity(POLL_HOTKEY_ACTIONS.len() + shared.layouts.len());
        let mut seen_vk = HashSet::new();

        for (act_idx, &act) in POLL_HOTKEY_ACTIONS.iter().enumerate() {
            let vk = vk_of(effective_key(&shared.hotkeys, act));
            if vk != 0 && seen_vk.insert(vk) {
                watch.push(WatchEntry {
                    key: WatchKey::Action(act_idx, vk),
                    vk,
                    target: WatchTarget::Action {
                        name: act,
                        cell_like: is_cell_like_action(act),
                        is_toggle_mouse: act == "toggle_mouse",
                    },
                });
            }
        }

        for (lay_idx, lay) in shared.layouts.iter().enumerate() {
            let vk = vk_of(&lay.switch_key);
            if vk != 0 && seen_vk.insert(vk) {
                watch.push(WatchEntry {
                    key: WatchKey::Layout(lay_idx, vk),
                    vk,
                    target: WatchTarget::Layout(lay_idx),
                });
            }
        }

        let has_features = shared.layouts.iter().any(|l| !l.feature_points.is_empty());
        Self {
            shared,
            watch,
            has_features,
        }
    }
}

/// 后台工作线程组管理器，负责启动、同步状态以及优雅停止所有工作线程。
pub struct BackgroundWorkers {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<Arc<CompiledWorkerState>>>,
    handles: Vec<JoinHandle<()>>,
}

impl BackgroundWorkers {
    /// 启动后台工作线程组（Windows 下启动热键轮询与特征点检测两个线程），通过 `on_wake` 回调通知宿主唤醒。
    pub fn start(
        initial: WorkerSharedState,
        tx: Sender<WorkerEvent>,
        on_wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(Arc::new(CompiledWorkerState::from_shared(
            initial,
        ))));
        let mut handles = Vec::new();

        if platform::IS_WINDOWS {
            {
                let stop_c = Arc::clone(&stop);
                let state_c = Arc::clone(&state);
                let tx_c = tx.clone();
                let on_wake_c = Arc::clone(&on_wake);
                handles.push(thread::spawn(move || {
                    poll_keys_loop(stop_c, state_c, tx_c, on_wake_c);
                }));
            }

            {
                let stop_c = Arc::clone(&stop);
                let state_c = Arc::clone(&state);
                let tx_c = tx;
                let on_wake_c = on_wake;
                handles.push(thread::spawn(move || {
                    feature_detect_loop(stop_c, state_c, tx_c, on_wake_c);
                }));
            }
        }

        Self {
            stop,
            state,
            handles,
        }
    }

    /// 使用最新的状态快照覆盖后台线程读取的共享状态。
    pub fn sync_state(&self, next: WorkerSharedState) {
        let compiled = Arc::new(CompiledWorkerState::from_shared(next));
        if let Ok(mut guard) = self.state.lock() {
            *guard = compiled;
        }
    }

    /// 通知所有后台线程退出并阻塞等待它们安全结束。
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for h in self.handles.drain(..) {
            let _ = h.join();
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
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<Arc<CompiledWorkerState>>>,
    tx: Sender<WorkerEvent>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) {
    let mut key_was_down: HashSet<WatchKey> = HashSet::new();
    let mut next_fire: HashMap<WatchKey, Instant> = HashMap::new();

    while !stop.load(Ordering::Acquire) {
        let snap = match state.lock() {
            Ok(g) => Arc::clone(&g),
            Err(_) => break,
        };

        if snap.shared.capturing {
            key_was_down.clear();
            next_fire.clear();
            thread::sleep(Duration::from_millis(12));
            continue;
        }

        let now = Instant::now();
        for entry in &snap.watch {
            let down = platform::is_vk_down(entry.vk);
            let was = key_was_down.contains(&entry.key);
            let mut fire = false;

            let is_cell_like = matches!(
                entry.target,
                WatchTarget::Action {
                    cell_like: true,
                    ..
                }
            );

            if down && !was {
                key_was_down.insert(entry.key);
                let delay = if is_cell_like {
                    Duration::from_millis(90)
                } else {
                    Duration::from_millis(220)
                };
                next_fire.insert(entry.key, now + delay);
                fire = true;
            } else if down && was {
                if let Some(&nf) = next_fire.get(&entry.key) {
                    if now >= nf {
                        let rate = if is_cell_like {
                            Duration::from_millis(45)
                        } else {
                            Duration::from_millis(120)
                        };
                        next_fire.insert(entry.key, now + rate);
                        fire = true;
                    }
                }
            } else if !down && was {
                key_was_down.remove(&entry.key);
                next_fire.remove(&entry.key);
            }

            if fire {
                let ev = match entry.target {
                    WatchTarget::Action {
                        is_toggle_mouse: true,
                        ..
                    } if was => continue,
                    WatchTarget::Action { name, .. } => WorkerEvent::Action(name.to_string()),
                    WatchTarget::Layout(lay_idx) => WorkerEvent::SwitchLayout(lay_idx),
                };
                let _ = tx.send(ev);
                on_wake();
            }
        }

        thread::sleep(if snap.shared.mouse_on {
            Duration::from_millis(3)
        } else {
            Duration::from_millis(12)
        });
    }
}

/// 检查指定背包界面的全部特征点是否都在当前屏幕对应像素的容差范围内。
fn layout_features_match(lay: &Layout, img_size: Option<(u32, u32)>) -> bool {
    if lay.feature_points.is_empty() {
        return false;
    }
    for p in &lay.feature_points {
        let (sx, sy) = lay.image_to_screen(p.x, p.y, img_size);
        let Some(rgb) = platform::sample_screen_rgb(sx, sy) else {
            return false;
        };
        if !p.matches_rgb(rgb) {
            return false;
        }
    }
    true
}

/// Matches screen pixels against layout feature points; keeps `cur_layout` when multiple match.
pub(crate) fn match_layout_features(
    layouts: &[Layout],
    cur_layout: usize,
    img_size: Option<(u32, u32)>,
) -> Option<usize> {
    let mut first_match = None;
    for (i, lay) in layouts.iter().enumerate() {
        if !lay.feature_points.is_empty() && layout_features_match(lay, img_size) {
            if i == cur_layout {
                return Some(cur_layout);
            }
            if first_match.is_none() {
                first_match = Some(i);
            }
        }
    }
    first_match
}

/// 屏幕特征点自动检测循环：定期采样匹配并在命中不同界面时发出自动切换事件。
fn feature_detect_loop(
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<Arc<CompiledWorkerState>>>,
    tx: Sender<WorkerEvent>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) {
    let mut cooldown_until = Instant::now();

    while !stop.load(Ordering::Acquire) {
        let snap = match state.lock() {
            Ok(g) => Arc::clone(&g),
            Err(_) => break,
        };
        if snap.has_features {
            let now = Instant::now();
            if now >= cooldown_until {
                if let Some(chosen) = match_layout_features(
                    &snap.shared.layouts,
                    snap.shared.layout_i,
                    snap.shared.img_size,
                ) {
                    if chosen != snap.shared.layout_i {
                        // 1s cooldown prevents rapid layout flapping during screen transitions.
                        cooldown_until = now + Duration::from_secs(1);
                        let _ = tx.send(WorkerEvent::FeatureSwitchLayout(chosen));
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
