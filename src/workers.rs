//! 后台工作线程模块：负责全局热键轮询与屏幕特征点颜色检测。

use crate::keys::{effective_key, is_cell_like_action, vk_of, POLL_HOTKEY_ACTIONS}; // 导入按键解析与热键动作常量
use crate::model::Layout; // 导入背包界面布局数据结构
use crate::platform; // 导入平台相关接口（按键状态、屏幕取色、系统标识）
use std::collections::{BTreeMap, HashMap, HashSet}; // 导入有序映射、哈希映射与哈希集合
use std::sync::atomic::{AtomicBool, Ordering}; // 导入原子布尔标志及内存序枚举
use std::sync::mpsc::Sender; // 导入多生产者单消费者通道发送端
use std::sync::{Arc, Mutex}; // 导入线程安全引用计数指针与互斥锁
use std::thread::{self, JoinHandle}; // 导入线程管理模块及线程句柄类型
use std::time::{Duration, Instant}; // 导入时间间隔与单调时钟时间点

/// 后台工作线程向主线程或宿主引擎发送的事件枚举。
#[derive(Debug, Clone)] // 自动派生调试打印与克隆能力
pub enum WorkerEvent {
    Action(String), // 触发了指定名称的快捷键动作（如移鼠开关、格子移动等）
    SwitchLayout(usize), // 通过界面专属快捷键切换到指定索引的背包界面
    FeatureSwitchLayout(usize), // 通过屏幕特征点颜色匹配自动切换到指定索引的界面
}

/// 主线程同步给后台工作线程的共享状态快照。
#[derive(Debug, Clone)] // 自动派生调试打印与克隆能力
pub struct WorkerSharedState {
    pub layouts: Vec<Layout>, // 当前配置文件中的所有背包界面列表
    pub layout_i: usize, // 当前激活的背包界面索引
    pub hotkeys: BTreeMap<String, String>, // 全局快捷键动作名到键名符号的映射表
    pub mouse_on: bool, // 是否已开启移鼠控制模式（决定轮询频率）
    pub capturing: bool, // 当前是否正在捕获用户按键（为 true 时暂停热键触发）
    pub img_size: Option<(u32, u32)>, // 当前加载截图的像素尺寸（宽, 高），用于坐标映射
}

/// 后台工作线程组管理器，负责启动、同步状态以及优雅停止所有工作线程。
pub struct BackgroundWorkers {
    stop: Arc<AtomicBool>, // 共享停止信号标志，设为 true 后工作线程退出循环
    state: Arc<Mutex<WorkerSharedState>>, // 线程安全的共享状态快照容器
    handles: Vec<JoinHandle<()>>, // 已启动后台线程的句柄集合，用于退出时等待回收
}

impl BackgroundWorkers {
    /// 启动后台工作线程组（Windows 下启动热键轮询与特征点检测两个线程），通过 `on_wake` 回调通知宿主唤醒。
    pub fn start(
        initial: WorkerSharedState, // 初始共享状态快照
        tx: Sender<WorkerEvent>, // 用于向上层发送事件的通道发送端
        on_wake: Arc<dyn Fn() + Send + Sync>, // 事件发送后触发的跨线程唤醒回调（解耦具体 UI 框架）
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false)); // 初始化原子停止标志为 false（运行中）
        let state = Arc::new(Mutex::new(initial)); // 将初始状态包装进互斥锁与 Arc 中以便多线程共享
        let mut handles = Vec::new(); // 创建存放线程句柄的动态数组

        if platform::IS_WINDOWS { // 仅在 Windows 平台下启动底层轮询与取色线程
            // 1. 全局热键轮询线程（基于 Win32 GetAsyncKeyState 实现低延迟按键检测）
            {
                let stop_c = Arc::clone(&stop); // 克隆停止标志引用传入线程 1
                let state_c = Arc::clone(&state); // 克隆共享状态引用传入线程 1
                let tx_c = tx.clone(); // 克隆事件发送通道传入线程 1
                let on_wake_c = Arc::clone(&on_wake); // 克隆唤醒回调引用传入线程 1
                handles.push(thread::spawn(move || { // 启动热键轮询后台线程并保存句柄
                    poll_keys_loop(stop_c, state_c, tx_c, on_wake_c); // 执行全局热键轮询主循环
                }));
            }

            // 2. 屏幕特征点颜色检测线程（用于自动识别当前游戏界面并切换布局）
            {
                let stop_c = Arc::clone(&stop); // 克隆停止标志引用传入线程 2
                let state_c = Arc::clone(&state); // 克隆共享状态引用传入线程 2
                let tx_c = tx; // 将剩余事件发送端所有权移入线程 2
                let on_wake_c = on_wake; // 将剩余唤醒回调所有权移入线程 2
                handles.push(thread::spawn(move || { // 启动特征点检测后台线程并保存句柄
                    feature_detect_loop(stop_c, state_c, tx_c, on_wake_c); // 执行特征点采样匹配主循环
                }));
            }
        }

        Self { // 构造并返回后台线程组管理器实例
            stop, // 保存停止信号引用
            state, // 保存共享状态锁引用
            handles, // 保存线程句柄列表
        }
    }

    /// 使用最新的状态快照覆盖后台线程读取的共享状态。
    pub fn sync_state(&self, next: WorkerSharedState) {
        if let Ok(mut guard) = self.state.lock() { // 成功获取共享状态互斥锁时
            *guard = next; // 将共享状态整体替换为最新快照
        }
    }

    /// 通知所有后台线程退出并阻塞等待它们安全结束。
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release); // 以 Release 内存序将停止标志置为 true
        for h in self.handles.drain(..) { // 逐个取出并消费所有已记录的线程句柄
            let _ = h.join(); // 等待对应后台线程执行完毕并忽略可能的 panic 结果
        }
    }
}

impl Drop for BackgroundWorkers { // 为线程组实现 Drop 特征以确保析构时不泄露线程
    fn drop(&mut self) {
        self.stop(); // 在对象销毁时自动触发停止与线程回收逻辑
    }
}

/// 全局热键轮询循环：支持首次按下触发、长按自动连发以及防重入去重。
fn poll_keys_loop(
    stop: Arc<AtomicBool>, // 共享停止标志
    state: Arc<Mutex<WorkerSharedState>>, // 共享状态快照锁
    tx: Sender<WorkerEvent>, // 事件发送通道
    on_wake: Arc<dyn Fn() + Send + Sync>, // 宿主唤醒回调
) {
    let mut key_was_down: HashSet<String> = HashSet::new(); // 记录上一轮已处于按下状态的按键令牌集合
    let mut next_fire: HashMap<String, Instant> = HashMap::new(); // 记录每个长按按键下次允许连发的时间点

    while !stop.load(Ordering::Acquire) { // 持续循环直到收到停止信号
        let snap = match state.lock() { // 尝试加锁并克隆当前状态快照，尽快释放锁
            Ok(g) => g.clone(), // 克隆一份本地快照供本轮检测使用
            Err(_) => break, // 若锁已中毒则安全退出轮询循环
        };

        if snap.capturing { // 若界面正在录入新快捷键
            key_was_down.clear(); // 清空按下记录以避免录入结束后误触发
            next_fire.clear(); // 清空连发计时器
            thread::sleep(Duration::from_millis(12)); // 休眠 12 毫秒降低空转 CPU 占用
            continue; // 跳过本轮热键扫描
        }

        let now = Instant::now(); // 获取本轮检测的当前单调时间戳
        let mut watch: Vec<(bool, String, usize, u16)> = Vec::new(); // 构建待监听列表：(是否动作键, 动作名, 界面索引, 虚拟键码)
        for &act in POLL_HOTKEY_ACTIONS { // 遍历所有需要全局轮询的动作名称
            let vk = vk_of(effective_key(&snap.hotkeys, act)); // 解析动作对应的有效键名并转为 Windows 虚拟键码
            watch.push((true, act.to_string(), 0, vk)); // 将动作热键项加入监听列表
        }
        for (i, lay) in snap.layouts.iter().enumerate() { // 遍历所有背包界面以收集专属切换键
            let vk = vk_of(&lay.switch_key); // 将该界面的切换键名转为虚拟键码
            watch.push((false, String::new(), i, vk)); // 将界面切换热键项加入监听列表
        }

        let mut seen_vk: HashSet<u16> = HashSet::new(); // 用于对同一虚拟键码去重，防止重复触发
        for (is_act, act_name, lay_idx, vk) in watch { // 依次检测每个监听项的按键物理状态
            if vk == 0 || !seen_vk.insert(vk) { // 若未绑定有效键码或本轮已处理过相同键码
                continue; // 跳过该监听项
            }
            let token = if is_act { // 为该监听项生成唯一状态标识键
                format!("act:{act_name}:{vk}") // 动作键令牌格式
            } else {
                format!("layout:{lay_idx}:{vk}") // 界面切换键令牌格式
            };
            let down = platform::is_vk_down(vk); // 查询系统当前该虚拟键码是否处于按下状态
            let was = key_was_down.contains(&token); // 检查上一轮该按键是否已经按下
            let mut fire = false; // 标记本轮是否需要派发触发事件

            if down && !was { // 边沿触发：按键由弹起变为刚按下
                key_was_down.insert(token.clone()); // 记录该按键现已按下
                let delay = if is_act && is_cell_like_action(&act_name) { // 按动作类型决定首次连发延迟
                    Duration::from_millis(90) // 格子移动/切区类动作使用较短的 90ms 首连延迟
                } else {
                    Duration::from_millis(220) // 其他功能键使用 220ms 首连延迟防止误连触
                };
                next_fire.insert(token.clone(), now + delay); // 设定下次连发的时间阈值
                fire = true; // 立即触发本次按键事件
            } else if down && was { // 持续按住状态：检查是否达到连发间隔
                if let Some(&nf) = next_fire.get(&token) { // 读取该按键的下次允许连发时间
                    if now >= nf { // 若当前时间已到达或超过连发时间点
                        let rate = if is_act && is_cell_like_action(&act_name) { // 按动作类型决定连发周期
                            Duration::from_millis(45) // 格子移动/切区类动作每 45ms 连发一次
                        } else {
                            Duration::from_millis(120) // 其他动作每 120ms 连发一次
                        };
                        next_fire.insert(token.clone(), now + rate); // 更新再下一次连发的时间阈值
                        fire = true; // 触发本次连发事件
                    }
                }
            } else if !down && was { // 按键已松开：清理按下记录与连发计时
                key_was_down.remove(&token); // 移除按下状态标记
                next_fire.remove(&token); // 移除连发时间戳
            }

            if fire { // 若本轮需要触发事件
                if is_act && act_name == "toggle_mouse" && was { // 移鼠总开关禁止长按连发，仅首次按下有效
                    continue; // 跳过连发触发
                }
                let ev = if is_act { // 根据监听项类型构造对应的后台事件
                    WorkerEvent::Action(act_name) // 构造热键动作事件
                } else {
                    WorkerEvent::SwitchLayout(lay_idx) // 构造界面切换事件
                };
                let _ = tx.send(ev); // 通过通道发送事件，若接收端已关闭则忽略错误
                on_wake(); // 调用宿主唤醒回调以立即处理新事件（例如触发界面重绘）
            }
        }

        thread::sleep(if snap.mouse_on { // 根据移鼠是否激活动态调整轮询间隔
            Duration::from_millis(3) // 移鼠开启时以约 3ms 高频轮询保证操作跟手
        } else {
            Duration::from_millis(12) // 移鼠关闭时以 12ms 节能轮询降低资源占用
        });
    }
}

/// 检查指定背包界面的全部特征点是否都在当前屏幕对应像素的容差范围内。
fn layout_features_match(lay: &Layout, img_size: Option<(u32, u32)>) -> bool {
    if lay.feature_points.is_empty() { // 若该界面未配置任何特征点
        return false; // 视为不启用特征匹配，直接返回 false
    }
    for p in &lay.feature_points { // 遍历该界面的每一个特征点
        let (sx, sy) = lay.image_to_screen(p.x, p.y, img_size); // 将截图坐标按目标分辨率换算为屏幕整数坐标
        let Some(rgb) = platform::sample_screen_rgb(sx, sy) else { // 实时采样该屏幕像素的 RGB 颜色
            return false; // 若采样失败则判定不匹配
        };
        if !p.matches_rgb(rgb) { // 比对采样颜色与目标颜色是否在容差范围内
            return false; // 只要有一个点不匹配即立即返回 false
        }
    }
    true // 所有特征点均通过颜色容差校验，返回 true
}

/// 屏幕特征点自动检测循环：定期采样匹配并在命中不同界面时发出自动切换事件。
fn feature_detect_loop(
    stop: Arc<AtomicBool>, // 共享停止标志
    state: Arc<Mutex<WorkerSharedState>>, // 共享状态快照锁
    tx: Sender<WorkerEvent>, // 事件发送通道
    on_wake: Arc<dyn Fn() + Send + Sync>, // 宿主唤醒回调
) {
    let mut cooldown_until = Instant::now(); // 切屏防抖冷却截止时间，避免短时间内反复跳变

    while !stop.load(Ordering::Acquire) { // 持续循环直到收到停止信号
        let snap = match state.lock() { // 加锁获取当前共享状态快照
            Ok(g) => g.clone(), // 克隆快照供本轮检测使用
            Err(_) => break, // 锁中毒时安全退出线程
        };
        let any_enabled = snap.layouts.iter().any(|l| !l.feature_points.is_empty()); // 检查是否存在任意配置了特征点的界面
        if any_enabled { // 仅在至少有一个界面启用特征点时执行屏幕采样
            let now = Instant::now(); // 获取当前单调时间点
            if now >= cooldown_until { // 若已度过切换防抖冷却期
                let mut matches = Vec::new(); // 收集本轮全部特征点匹配的界面索引列表
                for (i, lay) in snap.layouts.iter().enumerate() { // 遍历全部界面
                    if !lay.feature_points.is_empty() && layout_features_match(lay, snap.img_size) { // 检查该界面是否完全匹配
                        matches.push(i); // 记录匹配成功的界面索引
                    }
                }
                if !matches.is_empty() { // 若至少命中了一个界面
                    let chosen = if matches.contains(&snap.layout_i) { // 若当前界面本身就在命中集合中
                        snap.layout_i // 优先保持当前界面不变以减少抖动
                    } else {
                        matches[0] // 否则选取第一个命中的目标界面
                    };
                    if chosen != snap.layout_i { // 当目标界面与当前激活界面不同时
                        cooldown_until = now + Duration::from_secs(1); // 设置 1 秒防抖冷却期
                        let _ = tx.send(WorkerEvent::FeatureSwitchLayout(chosen)); // 发送自动切换界面事件
                        on_wake(); // 调用宿主唤醒回调以立即响应切换事件
                    }
                }
            }
            thread::sleep(Duration::from_millis(400)); // 特征点检测启用时每 400ms 采样一次
        } else {
            thread::sleep(Duration::from_secs(1)); // 未配置任何特征点时每 1 秒检查一次配置变更
        }
    }
}
