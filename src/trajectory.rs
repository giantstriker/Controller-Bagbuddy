//! 多模式拟人鼠标轨迹规划与落点微散布模块（纯 Rust 零外部随机库依赖）。
//!
//! 提供三档轨迹生成算法：
//! - [`MouseTrajectoryMode::HumanFast`]：非对称最小加加速度（Minimum-Jerk）+ 手腕生理微弧线 + ~1000Hz 抖动轮询步进；
//! - [`MouseTrajectoryMode::HumanNatural`]：经典 WindMouse 重力-风场物理迭代 + 减速阻尼收敛 + 长距离低概率微过冲回拉；
//! - [`MouseTrajectoryMode::LinearFast`]：原生自适应步数快速等分直线滑移。

use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// 鼠标移动轨迹模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MouseTrajectoryMode {
    /// 拟人极速跟手档（默认）：Fitts 时长曲线 + 早期速度峰值最小加加速度 + 手腕微弧线。
    #[default]
    HumanFast,
    /// 拟人自然档：WindMouse 重力与随机风场迭代收敛 + 远距离低概率微过冲回拉。
    HumanNatural,
    /// 快速直线档：自适应 8/14/22/26 步匀速直线滑移。
    LinearFast,
}

impl MouseTrajectoryMode {
    /// 返回稳定的 `snake_case` 模式标识符。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HumanFast => "human_fast",
            Self::HumanNatural => "human_natural",
            Self::LinearFast => "linear_fast",
        }
    }

    /// 大小写不敏感地解析轨迹模式名称；未知字符串返回 `None`。
    pub fn from_str_lossy(mode_name: &str) -> Option<Self> {
        match mode_name.trim().to_ascii_lowercase().as_str() {
            "human_fast" | "human-fast" | "humanfast" => Some(Self::HumanFast),
            "human_natural" | "human-natural" | "humannatural" | "wind" | "windmouse" => {
                Some(Self::HumanNatural)
            }
            "linear_fast" | "linear-fast" | "linearfast" | "linear" => Some(Self::LinearFast),
            _ => None,
        }
    }

    /// 转换为 C ABI / FFI 整数枚举常量。
    pub fn to_ffi_code(self) -> i32 {
        match self {
            Self::LinearFast => 0,
            Self::HumanFast => 1,
            Self::HumanNatural => 2,
        }
    }

    /// 从 C ABI / FFI 整数枚举常量还原轨迹模式；非法值返回 `None`。
    pub fn from_ffi_code(mode_code: i32) -> Option<Self> {
        match mode_code {
            0 => Some(Self::LinearFast),
            1 => Some(Self::HumanFast),
            2 => Some(Self::HumanNatural),
            _ => None,
        }
    }
}

fn default_landing_jitter_px() -> u8 {
    2
}

fn default_duration_scale() -> f64 {
    1.0
}

fn default_arc_intensity() -> f64 {
    1.0
}

/// 鼠标移动轨迹与落点微散布配置。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MouseMotionConfig {
    #[serde(default)]
    pub mode: MouseTrajectoryMode,
    #[serde(default = "default_landing_jitter_px")]
    pub landing_jitter_px: u8,
    #[serde(default = "default_duration_scale")]
    pub duration_scale: f64,
    #[serde(default = "default_arc_intensity")]
    pub arc_intensity: f64,
}

impl Default for MouseMotionConfig {
    fn default() -> Self {
        Self {
            mode: MouseTrajectoryMode::HumanFast,
            landing_jitter_px: default_landing_jitter_px(),
            duration_scale: default_duration_scale(),
            arc_intensity: default_arc_intensity(),
        }
    }
}

impl MouseMotionConfig {
    /// 清洗并裁剪越界或非有限浮点参数，确保运行期物理计算数值安全。
    pub fn sanitized(self) -> Self {
        let duration_scale = if self.duration_scale.is_finite() {
            self.duration_scale.clamp(0.25, 4.0)
        } else {
            default_duration_scale()
        };
        let arc_intensity = if self.arc_intensity.is_finite() {
            self.arc_intensity.clamp(0.0, 2.5)
        } else {
            default_arc_intensity()
        };
        Self {
            mode: self.mode,
            landing_jitter_px: self.landing_jitter_px.min(32),
            duration_scale,
            arc_intensity,
        }
    }
}

/// 基于 SplitMix64 的轻量无依赖伪随机数生成器。
#[derive(Debug, Clone)]
pub struct TrajectoryRng {
    state: u64,
}

impl TrajectoryRng {
    /// 由固定 64 位种子初始化确定性 PRNG（便于单元测试复现）。
    pub fn from_seed(seed: u64) -> Self {
        Self {
            state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
        }
    }

    /// 混合系统时钟纳秒、单调计时器、原子递增序列与线程 ID 构造高熵 PRNG。
    pub fn from_entropy() -> Self {
        static ENTROPY_COUNTER: AtomicU64 = AtomicU64::new(1);
        static START_INSTANT: OnceLock<Instant> = OnceLock::new();

        let wall_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0xD1B5_4A32_D192_ED03);
        let mono_nanos = START_INSTANT
            .get_or_init(Instant::now)
            .elapsed()
            .as_nanos() as u64;
        let seq = ENTROPY_COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);

        let mut hasher = DefaultHasher::new();
        std::thread::current().id().hash(&mut hasher);
        let thread_hash = hasher.finish();

        let mixed = wall_nanos
            ^ mono_nanos.rotate_left(21)
            ^ seq.wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ thread_hash.rotate_left(37);
        let mut rng = Self::from_seed(mixed);
        let _ = rng.next_u64();
        rng
    }

    /// 生成下一个 64 位无符号随机整数。
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 生成 `[0.0, 1.0)` 区间内的均匀分布双精度浮点数。
    pub fn next_f64(&mut self) -> f64 {
        const INV_2_POW_53: f64 = 1.0 / ((1u64 << 53) as f64);
        ((self.next_u64() >> 11) as f64) * INV_2_POW_53
    }

    /// 生成 `[-1.0, 1.0]` 区间内的中心加权对称三角分布随机数 `(u1 + u2) - 1.0`。
    pub fn symmetric_triangular(&mut self) -> f64 {
        (self.next_f64() + self.next_f64()) - 1.0
    }

    /// 生成 `[min, max)` 区间内的均匀分布浮点数。
    pub fn range_f64(&mut self, min: f64, max: f64) -> f64 {
        min + (max - min) * self.next_f64()
    }

    /// 生成 `[min, max_inclusive]` 闭区间内的均匀分布整数。
    pub fn range_u64(&mut self, min: u64, max_inclusive: u64) -> u64 {
        if max_inclusive <= min {
            return min;
        }
        let span = max_inclusive - min + 1;
        min + (self.next_u64() % span)
    }
}

/// 单步绝对屏幕浮点目标位置与步进等待微秒数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrajectoryStep {
    pub x: f64,
    pub y: f64,
    pub wait_micros: u64,
}

/// 完整规划出的鼠标滑移路径（含落点散布后的最终整数屏幕坐标与中间采样步）。
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedTrajectory {
    pub final_x: i32,
    pub final_y: i32,
    pub steps: Vec<TrajectoryStep>,
}

/// 在圆盘半径 `jitter_radius_px` 内按中心加权极坐标分布采样最终落点。
///
/// - 当 `jitter_radius_px == 0` 时严格返回 `(target_x, target_y)`；
/// - 否则保证整数偏移 `(dx, dy)` 同时满足欧氏半径 `dx^2 + dy^2 <= r^2` 与切比雪夫半径 `<= r`。
pub fn sample_landing_point(
    target_x: i32,
    target_y: i32,
    jitter_radius_px: u8,
    rng: &mut TrajectoryRng,
) -> (i32, i32) {
    let clamped_radius = jitter_radius_px.min(32);
    if clamped_radius == 0 {
        return (target_x, target_y);
    }

    let max_radius = clamped_radius as f64;
    let max_radius_i32 = clamped_radius as i32;
    let max_radius_sq = max_radius_i32 * max_radius_i32;

    // |symmetric_triangular()| has PDF f(u) = 2*(1-u) on [0, 1], peaking at 0 (cell center).
    let unit_radius = rng.symmetric_triangular().abs();
    let radius = max_radius * unit_radius;
    let angle = rng.next_f64() * std::f64::consts::TAU;

    let raw_dx = radius * angle.cos();
    let raw_dy = radius * angle.sin();

    let mut dx = (raw_dx.round() as i32).clamp(-max_radius_i32, max_radius_i32);
    let mut dy = (raw_dy.round() as i32).clamp(-max_radius_i32, max_radius_i32);
    if dx * dx + dy * dy > max_radius_sq {
        dx = raw_dx.trunc() as i32;
        dy = raw_dy.trunc() as i32;
    }

    (target_x.saturating_add(dx), target_y.saturating_add(dy))
}

/// 根据起点、名义目标点与轨迹配置规划完整鼠标轨迹。
pub fn plan_trajectory(
    start_x: i32,
    start_y: i32,
    target_x: i32,
    target_y: i32,
    motion_config: MouseMotionConfig,
    rng: &mut TrajectoryRng,
) -> PlannedTrajectory {
    let config = motion_config.sanitized();
    let (final_x, final_y) =
        sample_landing_point(target_x, target_y, config.landing_jitter_px, rng);

    if start_x == final_x && start_y == final_y {
        return PlannedTrajectory {
            final_x,
            final_y,
            steps: Vec::new(),
        };
    }

    let steps = match config.mode {
        MouseTrajectoryMode::HumanFast => {
            plan_human_fast(start_x, start_y, final_x, final_y, config, rng)
        }
        MouseTrajectoryMode::HumanNatural => {
            plan_human_natural(start_x, start_y, final_x, final_y, config, rng)
        }
        MouseTrajectoryMode::LinearFast => {
            plan_linear_fast(start_x, start_y, final_x, final_y, config)
        }
    };

    PlannedTrajectory {
        final_x,
        final_y,
        steps,
    }
}

#[inline]
fn min_jerk_quintic(t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    t3 * (10.0 + t * (-15.0 + 6.0 * t))
}

#[inline]
fn cubic_bezier_point(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    s: f64,
) -> (f64, f64) {
    let inv = 1.0 - s;
    let inv2 = inv * inv;
    let inv3 = inv2 * inv;
    let s2 = s * s;
    let s3 = s2 * s;
    let w0 = inv3;
    let w1 = 3.0 * inv2 * s;
    let w2 = 3.0 * inv * s2;
    let w3 = s3;
    (
        w0 * p0.0 + w1 * p1.0 + w2 * p2.0 + w3 * p3.0,
        w0 * p0.1 + w1 * p1.1 + w2 * p2.1 + w3 * p3.1,
    )
}

fn plan_human_fast(
    start_x: i32,
    start_y: i32,
    final_x: i32,
    final_y: i32,
    config: MouseMotionConfig,
    rng: &mut TrajectoryRng,
) -> Vec<TrajectoryStep> {
    let p0 = (start_x as f64, start_y as f64);
    let p3 = (final_x as f64, final_y as f64);
    let chord_x = p3.0 - p0.0;
    let chord_y = p3.1 - p0.1;
    let euclidean_dist = chord_x.hypot(chord_y);

    // Fitts-like duration curve (~16..38ms at scale 1.0 across typical inventory spans).
    let base_ms =
        (14.0 + 5.2 * (1.0 + euclidean_dist / 28.0).log2()) * config.duration_scale;
    let target_total_micros = (base_ms * 1000.0).round().max(2400.0) as u64;

    // Sample ~1000Hz jittered USB polling intervals (850..=1250 µs).
    let mut waits = Vec::with_capacity(((target_total_micros / 950) as usize).max(8) + 2);
    let mut accumulated_micros = 0u64;
    while accumulated_micros < target_total_micros {
        let interval = rng.range_u64(850, 1250);
        waits.push(interval);
        accumulated_micros += interval;
    }
    // Guarantee enough points even at extreme duration_scale = 0.25 so arc & velocity profile stay crisp.
    while waits.len() < 8 {
        let interval = rng.range_u64(850, 1250);
        waits.push(interval);
        accumulated_micros += interval;
    }
    if accumulated_micros > target_total_micros + 1500 && waits.len() == 8 {
        let scale = target_total_micros as f64 / accumulated_micros as f64;
        accumulated_micros = 0;
        for wait in &mut waits {
            *wait = ((*wait as f64 * scale).round() as u64).max(250);
            accumulated_micros += *wait;
        }
    }

    let inv_dist = 1.0 / euclidean_dist;
    let normal_x = -chord_y * inv_dist;
    let normal_y = chord_x * inv_dist;
    let random_sign = if (rng.next_u64() & 1) == 0 { 1.0 } else { -1.0 };
    let arc_mag =
        (euclidean_dist * rng.range_f64(0.035, 0.075)).min(28.0) * config.arc_intensity * random_sign;

    let p1 = (
        p0.0 + chord_x * 0.32 + normal_x * arc_mag,
        p0.1 + chord_y * 0.32 + normal_y * arc_mag,
    );
    let p2 = (
        p0.0 + chord_x * 0.68 + normal_x * arc_mag,
        p0.1 + chord_y * 0.68 + normal_y * arc_mag,
    );

    let tremor_scale = config.arc_intensity.clamp(0.0, 1.5) * (euclidean_dist / 60.0).min(1.0);
    let total_micros_f64 = accumulated_micros.max(1) as f64;
    let step_count = waits.len();
    let mut steps = Vec::with_capacity(step_count);
    let mut elapsed_micros = 0u64;

    for (index, &wait_micros) in waits.iter().enumerate() {
        elapsed_micros += wait_micros;
        if index + 1 == step_count {
            steps.push(TrajectoryStep {
                x: p3.0,
                y: p3.1,
                wait_micros,
            });
            break;
        }

        let u = (elapsed_micros as f64 / total_micros_f64).clamp(0.0, 1.0);
        // Warp normalized time (u^0.72) to shift peak velocity earlier (~33-36% of glide),
        // leaving ~64% of movement duration for smooth aiming deceleration.
        let u_warped = u.powf(0.72);
        let progress = min_jerk_quintic(u_warped);
        let (bx, by) = cubic_bezier_point(p0, p1, p2, p3, progress);

        let decay = (1.0 - progress).powi(2) * 0.45 * tremor_scale;
        let tremor_x = rng.symmetric_triangular() * decay;
        let tremor_y = rng.symmetric_triangular() * decay;

        steps.push(TrajectoryStep {
            x: bx + tremor_x,
            y: by + tremor_y,
            wait_micros,
        });
    }

    steps
}

fn plan_human_natural(
    start_x: i32,
    start_y: i32,
    final_x: i32,
    final_y: i32,
    config: MouseMotionConfig,
    rng: &mut TrajectoryRng,
) -> Vec<TrajectoryStep> {
    const MAX_TOTAL_STEPS: usize = 160;
    const SQRT_3: f64 = 1.732_050_807_568_877_2;
    const SQRT_5: f64 = 2.236_067_977_499_79;

    let start_xf = start_x as f64;
    let start_yf = start_y as f64;
    let final_xf = final_x as f64;
    let final_yf = final_y as f64;
    let total_dx = final_xf - start_xf;
    let total_dy = final_yf - start_yf;
    let euclidean_dist = total_dx.hypot(total_dy);

    // ~15% chance on long glides (>= 180px) to slightly overshoot by 2..4px and pull back over 3..5 steps.
    let use_overshoot =
        euclidean_dist >= 180.0 && config.arc_intensity > 0.2 && rng.next_f64() < 0.15;
    let pullback_steps = if use_overshoot {
        3 + (rng.next_u64() % 3) as usize
    } else {
        0
    };

    let (aim_x, aim_y) = if use_overshoot {
        let overshoot_mag = rng.range_f64(2.0, 4.0);
        let base_angle = total_dy.atan2(total_dx);
        let slight_angle = base_angle + rng.symmetric_triangular() * 0.22;
        (
            final_xf + overshoot_mag * slight_angle.cos(),
            final_yf + overshoot_mag * slight_angle.sin(),
        )
    } else {
        (final_xf, final_yf)
    };

    // Reserve 1 slot for exact final convergence when not overshooting, or `pullback_steps` when overshooting.
    let main_step_budget = if use_overshoot {
        MAX_TOTAL_STEPS - pullback_steps
    } else {
        MAX_TOTAL_STEPS - 1
    };

    let gravity = 9.0;
    let base_wind = 3.2 * config.arc_intensity;
    let base_max_step = (euclidean_dist / 18.0).clamp(5.0, 145.0);
    let decel_radius = (euclidean_dist * 0.36).clamp(24.0, 260.0);

    let mut cur_x = start_xf;
    let mut cur_y = start_yf;
    let mut wind_x = 0.0_f64;
    let mut wind_y = 0.0_f64;
    let mut velo_x = 0.0_f64;
    let mut velo_y = 0.0_f64;

    let mut raw_points: Vec<(f64, f64, u64)> = Vec::with_capacity(96);

    for _ in 0..main_step_budget {
        let rem_dx = aim_x - cur_x;
        let rem_dy = aim_y - cur_y;
        let dist = rem_dx.hypot(rem_dy);
        if dist <= 0.85 {
            break;
        }

        let damping_ratio = if dist < decel_radius {
            (dist / decel_radius).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let wind_mag = base_wind * damping_ratio;

        wind_x = wind_x / SQRT_3 + rng.symmetric_triangular() * wind_mag / SQRT_5;
        wind_y = wind_y / SQRT_3 + rng.symmetric_triangular() * wind_mag / SQRT_5;

        if dist < decel_radius {
            // Dampen existing momentum inside the deceleration zone so wind never causes orbiting.
            velo_x *= 0.62 + 0.28 * damping_ratio;
            velo_y *= 0.62 + 0.28 * damping_ratio;
        }

        velo_x += wind_x + gravity * rem_dx / dist;
        velo_y += wind_y + gravity * rem_dy / dist;

        let local_max_step = if dist < decel_radius {
            (0.85 + (base_max_step - 0.85) * damping_ratio.powf(0.82)).min(dist)
        } else {
            base_max_step.min(dist)
        };

        let velo_norm = velo_x.hypot(velo_y);
        if velo_norm > local_max_step && velo_norm > 1e-9 {
            let scale = local_max_step / velo_norm;
            velo_x *= scale;
            velo_y *= scale;
        }

        cur_x += velo_x;
        cur_y += velo_y;
        let base_wait = rng.range_u64(900, 1650);
        raw_points.push((cur_x, cur_y, base_wait));
    }

    if use_overshoot {
        let over_x = cur_x;
        let over_y = cur_y;
        for pull_idx in 1..=pullback_steps {
            let t = pull_idx as f64 / pullback_steps as f64;
            let s = min_jerk_quintic(t);
            let px = if pull_idx == pullback_steps {
                final_xf
            } else {
                over_x + (final_xf - over_x) * s
            };
            let py = if pull_idx == pullback_steps {
                final_yf
            } else {
                over_y + (final_yf - over_y) * s
            };
            raw_points.push((px, py, rng.range_u64(950, 1500)));
        }
    } else if let Some(last) = raw_points.last_mut() {
        let snap_dist = (final_xf - last.0).hypot(final_yf - last.1);
        if snap_dist <= 1.25 {
            last.0 = final_xf;
            last.1 = final_yf;
        } else {
            raw_points.push((final_xf, final_yf, rng.range_u64(900, 1450)));
        }
    } else {
        raw_points.push((final_xf, final_yf, rng.range_u64(900, 1450)));
    }

    // Scale wait times by `duration_scale`, capping unscaled glide duration reasonably (~120ms max at scale 1.0).
    let unscaled_total_micros: u64 = raw_points.iter().map(|&(_, _, wait)| wait).sum();
    let cap_factor = if unscaled_total_micros > 120_000 {
        120_000.0 / (unscaled_total_micros as f64)
    } else {
        1.0
    };
    let effective_time_scale = config.duration_scale * cap_factor;

    raw_points
        .into_iter()
        .map(|(x, y, base_wait)| TrajectoryStep {
            x,
            y,
            wait_micros: ((base_wait as f64 * effective_time_scale).round() as u64).max(200),
        })
        .collect()
}

fn plan_linear_fast(
    start_x: i32,
    start_y: i32,
    final_x: i32,
    final_y: i32,
    config: MouseMotionConfig,
) -> Vec<TrajectoryStep> {
    let total_delta_x = final_x - start_x;
    let total_delta_y = final_y - start_y;
    let max_distance = total_delta_x.abs().max(total_delta_y.abs());

    let step_count: usize = if max_distance < 80 {
        8
    } else if max_distance < 250 {
        14
    } else if max_distance < 500 {
        22
    } else {
        26
    };

    let base_micros: f64 = if step_count <= 14 {
        500.0
    } else if step_count <= 22 {
        600.0
    } else {
        700.0
    };
    let wait_micros = ((base_micros * config.duration_scale).round() as u64).max(100);

    let mut steps = Vec::with_capacity(step_count);
    for step_index in 1..=step_count {
        if step_index == step_count {
            steps.push(TrajectoryStep {
                x: final_x as f64,
                y: final_y as f64,
                wait_micros,
            });
        } else {
            let ratio = step_index as f64 / step_count as f64;
            steps.push(TrajectoryStep {
                x: start_x as f64 + (total_delta_x as f64) * ratio,
                y: start_y as f64 + (total_delta_y as f64) * ratio,
                wait_micros,
            });
        }
    }
    steps
}
