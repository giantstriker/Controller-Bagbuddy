# Controller Bagbuddy

<img src="bagbuddy-icon-256.png" alt="Controller Bagbuddy" width="128">

界面默认中文。Demo 左侧点 **中文 / English** 可切换界面语言。英文说明在文末折叠区，点开即可在本页阅读，不用跳到别的文件。

**超轻量级背包/网格导航 SDK**（默认零 GUI、零图像解码、零剪贴板膨胀，100% 纯 Rust 原生实现），面向需要接入格子网格计算、跨区跳转、特征点识色与闭环平滑移鼠的外部宿主软件。随仓库提供的发行版 EXE（`Controller-Bagbuddy.exe`，通过 `--features demo-gui` 编译）作为 **交互式可视化 Demo 与配置绘制工具**，用于直观框选大区、取色标点、测试移鼠，并导出标准 `configs/*.json` 供宿主软件直接加载。

## 产品定位与三大集成方式

Controller Bagbuddy 采用 **SDK-first** 架构，默认编译（`default = []`）**仅依赖 `serde`、`serde_json` 与（Windows 下的）`windows-sys`**，不引入 `egui`/`eframe`/`rfd`/`image`/`arboard` 等任何重型 GUI 或图像编解码依赖，提供 **3 种开箱即用的外部软件集成路径**：

1. **Rust Crate SDK（默认零 GUI，极简依赖）**：直接引入 `controller-bagbuddy` 嵌入 `BagbuddyEngine` 与事件回调 `BagbuddyCallbacks`。
2. **超轻量 C ABI 动态库（`controller_bagbuddy.dll` + `include/bagbuddy.h`）**：默认无头构建生成的原生 C ABI DLL，27 个空指针与 `catch_unwind` 安全导出函数，可直接胶水接入 C / C++ / C# / Python / Node.js。
3. **JSON-RPC 标准输入输出桥接（`--json-rpc`）与无头 CLI（`--headless` / `--dump-json`）**：任意脚本、Electron、AutoHotkey 或跨语言进程通过管道收发行分隔 JSON 即可驱动完整引擎。

> **发行版双产物说明**：
> - **`Controller-Bagbuddy-SDK-<tag>-win64.zip`（主力集成包）**：包含零 GUI 超小体积 `controller_bagbuddy.dll`（及导入库 `controller_bagbuddy.dll.lib`）、`include/bagbuddy.h`、`examples/c_ffi_demo.c` 与说明文档。
> - **`Controller-Bagbuddy-Demo-<tag>-win64.zip`（可视化 Demo / 配置编辑器）**：包含 `Controller-Bagbuddy.exe`（`--features demo-gui` 构建）与样例 `configs/`，用于快速体验功能、在截图上划格子/采特征点，并将生成的 `configs/*.json` 交付给外部宿主 SDK。

### 集成方式一：Rust Crate SDK（默认零 GUI）

默认特性已为空（`default = []`），无需额外关闭 `default-features`，即可仅以 `serde` + `serde_json` + `windows-sys` 嵌入完整无头引擎：

```toml
[dependencies]
controller-bagbuddy = { git = "https://github.com/giantstriker/Controller-Bagbuddy" }
```

完整可运行示例见 [`examples/rust_sdk_demo.rs`](examples/rust_sdk_demo.rs)（直接运行 `cargo run --example rust_sdk_demo`）：

```rust
use controller_bagbuddy::{
    BagbuddyCallbacks, BagbuddyEngine, MouseTrajectoryMode, StepOutcome,
};
use std::sync::Arc;

struct MyHooks;

impl BagbuddyCallbacks for MyHooks {
    fn on_layout_switched(&self, idx: usize, name: &str) {
        println!("切换界面: #{idx} {name}");
    }
    fn on_cell_moved(&self, region_idx: usize, cell_idx: usize, sx: i32, sy: i32) {
        println!("大区 {region_idx} 格 {cell_idx} -> 屏幕({sx}, {sy})");
    }
}

fn main() -> Result<(), String> {
    // 从配置目录加载，或使用 BagbuddyEngine::from_json(json_str) 纯内存初始化
    let mut engine = BagbuddyEngine::new(".");
    engine.set_callbacks(Some(Arc::new(MyHooks)));
    engine.set_image_size(Some((1920, 1080)));
    engine.set_cross_region(true);
    // 配置拟人极速轨迹（默认）与 ±2px 落点微散布（设 0 则精确落心）
    engine.set_trajectory_mode(MouseTrajectoryMode::HumanFast);
    engine.set_landing_jitter_px(2);

    if let Some((x, y)) = engine.current_screen_point() {
        println!("当前落点: ({x}, {y})");
    }
    match engine.step(1, 0) {
        StepOutcome::Moved { region_idx, cell_index, switched_region } => {
            println!("步进完成: region={region_idx}, cell={cell_index}, crossed={switched_region}");
        }
        StepOutcome::BlockedAtEdge => println!("到达边缘"),
        StepOutcome::Empty => println!("当前大区无格子"),
    }

    let json = engine.export_json()?;
    println!("导出字节数: {}", json.len());
    Ok(())
}
```

常用方法：`new`、`from_json`、`export_json`、`load_profile`、`save_profile`、`list_profiles`、`layouts`、`current_layout`、`switch_layout`、`add_layout`、`regions`、`current_region`、`select_region`、`add_region`、`link_regions`、`clear_region_links`、`set_cross_region`、`set_global_lock`、`set_image_size`、`current_screen_point`、`step`、`move_to_current`、`mouse_motion_config`、`set_mouse_motion_config`、`set_trajectory_mode`、`set_landing_jitter_px`、`set_mouse_active`、`set_overlay`、`detect_layout_once`、`start_workers`、`stop_workers`、`poll_events`、`set_language`、`set_hotkey`（同时重导出 `plan_trajectory`、`MouseMotionConfig`、`MouseTrajectoryMode`、`TrajectoryRng` 供无头轨迹规划与预览）。

### 集成方式二：超轻量 C ABI 动态库（C / C++ / C# / Python / Node）

执行 `cargo build --release --lib`（或直接下载 Release 中的 `Controller-Bagbuddy-SDK-<tag>-win64.zip`）即可获得零 GUI 超小体积 `controller_bagbuddy.dll` 与配套头文件 [`include/bagbuddy.h`](include/bagbuddy.h)。所有 27 个导出函数均内置空指针防护与 `catch_unwind` 异常隔离：

- 生命周期：`bagbuddy_create`、`bagbuddy_create_from_json`、`bagbuddy_destroy`、`bagbuddy_version`
- 配置读写：`bagbuddy_load_profile`、`bagbuddy_save_profile`、`bagbuddy_export_json`、`bagbuddy_free_string`
- 布局与大区：`bagbuddy_layout_count`、`bagbuddy_current_layout`、`bagbuddy_switch_layout`、`bagbuddy_region_count`、`bagbuddy_current_region`、`bagbuddy_select_region`
- 导航与控制：`bagbuddy_set_image_size`、`bagbuddy_set_cross_region`、`bagbuddy_set_mouse_active`、`bagbuddy_set_overlay`、`bagbuddy_step`、`bagbuddy_move_to_current`、`bagbuddy_get_current_point`、`bagbuddy_detect_layout`
- 拟人轨迹与落点微散布：`bagbuddy_set_trajectory_mode`、`bagbuddy_get_trajectory_mode`、`bagbuddy_set_landing_jitter`、`bagbuddy_get_landing_jitter`、`bagbuddy_set_motion_params`（轨迹常量：`BAGBUDDY_TRAJECTORY_HUMAN_FAST = 1` [默认]、`BAGBUDDY_TRAJECTORY_HUMAN_NATURAL = 2`、`BAGBUDDY_TRAJECTORY_LINEAR_FAST = 0`）

完整 C 语言调用示例见 [`examples/c_ffi_demo.c`](examples/c_ffi_demo.c)：

```c
#include "bagbuddy.h"
#include <stdio.h>

int main(void) {
    BagbuddyHandle *h = bagbuddy_create_from_json(json_text);
    if (!h) return 1;

    bagbuddy_set_image_size(h, 1920, 1080);
    bagbuddy_set_motion_params(h, BAGBUDDY_TRAJECTORY_HUMAN_FAST, 2, 1.0, 1.0);
    BagbuddyPoint pt = bagbuddy_get_current_point(h);
    printf("version=%s point=(%d,%d) valid=%u\n", bagbuddy_version(), pt.x, pt.y, pt.valid);

    BagbuddyStepResult step = bagbuddy_step(h, 1, 0);
    printf("status=%d region=%zu cell=%zu screen=(%d,%d)\n",
           step.status, step.region_idx, step.cell_index, step.screen_x, step.screen_y);

    char *exported = bagbuddy_export_json(h);
    if (exported) {
        puts(exported);
        bagbuddy_free_string(exported);
    }

    bagbuddy_destroy(h);
    return 0;
}
```

其他语言胶水参考：
- **C# (P/Invoke)**：`[DllImport("controller_bagbuddy.dll", CallingConvention = CallingConvention.Cdecl)]` 对应声明 `bagbuddy_create_from_json` / `bagbuddy_step` / `bagbuddy_destroy`。
- **Python (`ctypes`)**：`lib = ctypes.CDLL("./controller_bagbuddy.dll")` 绑定参数与返回类型后直接调用，无需启动子进程。
- **Node.js (`koffi` / `ffi-napi`)**：加载 `controller_bagbuddy.dll` 并映射 `BagbuddyPoint` / `BagbuddyStepResult` 结构体。

### 集成方式三：JSON-RPC 标准输入输出桥接与无头 CLI

无论使用无头编译的 CLI 还是 Demo 发行版 `Controller-Bagbuddy.exe`，都原生支持通过命令行参数与标准输入输出直接胶水接入（Python / Node.js / Electron / C# / AutoHotkey 等）：

```bat
Controller-Bagbuddy.exe --version
Controller-Bagbuddy.exe --help
Controller-Bagbuddy.exe --dump-json --no-admin
Controller-Bagbuddy.exe --json-rpc --no-admin --app-dir .
Controller-Bagbuddy.exe --headless --mouse --overlay
```

`--json-rpc` 采用 **逐行 JSON**（NDJSON）协议：向 `stdin` 写入单行 JSON 请求，立即从 `stdout` 读取单行 JSON 响应（支持可选 `"id"` 字段原样透传）：

```json
{"cmd":"status","id":1}
{"cmd":"switch_layout","idx":0,"id":2}
{"cmd":"select_region","idx":0,"id":3}
{"cmd":"set_cross_region","on":true,"id":4}
{"cmd":"set_image_size","width":1920,"height":1080,"id":5}
{"cmd":"set_motion","mode":"human_fast","jitter_px":2,"duration_scale":1.0,"arc_intensity":1.0,"id":6}
{"cmd":"step","dcol":1,"drow":0,"id":7}
{"cmd":"get_point","id":8}
{"cmd":"move_to_current","id":9}
{"cmd":"set_mouse","on":false,"id":10}
{"cmd":"set_overlay","on":false,"id":11}
{"cmd":"detect_layout","id":12}
{"cmd":"list_profiles","id":13}
{"cmd":"load_profile","name":"default","id":14}
{"cmd":"save_profile","id":15}
{"cmd":"export_json","id":16}
{"cmd":"quit","id":17}
```

其中 `status` 响应同时包含当前 `"trajectory_mode"`（`"human_fast"` / `"human_natural"` / `"linear_fast"`）与 `"landing_jitter_px"`；`set_motion` 支持按需传入 `"mode"`（或 `"trajectory_mode"`）、`"jitter_px"`（或 `"landing_jitter_px"`）、`"duration_scale"` 与 `"arc_intensity"`。

典型响应示例：

```json
{"cmd":"step","id":7,"ok":true,"outcome":"moved","point":{"valid":true,"x":100,"y":64},"region_idx":0,"cell_index":1,"switched_region":false}
```

## 交互式 Demo / 配置绘制工具（`Controller-Bagbuddy.exe`）

`Controller-Bagbuddy.exe`（由可选特性 `--features demo-gui` 编译）是本 SDK 的官方交互式可视化 Demo 与配置 authoring 工具：

- **直观演示 SDK 全部核心能力**：拖拽划分大区、设置行列与原点、双向链接跨区、特征点识色、热键闭环移鼠与 Win32 点击穿透辅助线。
- **配置制作与导出工作流**：在 Demo 中加载游戏截图 → 框选大区并微调 → 标定特征点 → 点 **保存 / 复制JSON / 导出** 得到标准 `configs/<name>.json` → 直接交给宿主软件通过 Rust SDK、`controller_bagbuddy.dll` 或 `--json-rpc` 加载执行。
- **纯 Rust 零外部运行时**：不依赖 Python / Tkinter / Pillow / PyInstaller；程序只动光标，不读物品、不注入游戏。

### 核心特性一览

- [x] **默认零 GUI 超轻量 SDK**：默认构建仅依赖 `serde`、`serde_json`、`windows-sys`，无图像编解码与 GUI 负担
- [x] **三大集成接口**：Rust Crate SDK / C ABI DLL（`controller_bagbuddy.dll` + `include/bagbuddy.h`）/ CLI JSON-RPC 桥接
- [x] **可视化 Demo 编辑器（`--features demo-gui`）**：打开截图或从剪贴板粘贴，拖拽划分大区
- [x] 按列、行自动算格子；落点可选格子中心或左上角
- [x] 多套界面（背包 / 仓库 / 商店），各自分辨率和切换热键
- [x] 大区按中心位置双向链接，走到边缘可以跨区
- [x] 特征点识色，屏幕上的界面变了就自动切布局
- [x] **三档移鼠轨迹 + 落点微散布**：内置 **拟人极速跟手档 `human_fast`（默认）**、**拟人自然 WindMouse 档 `human_natural`** 与 **快速直线档 `linear_fast`**，配合默认 **`±2px` 落点微散布**（`landing_jitter_px`，设 `0` 精确落心）与闭环亚像素 `SendInput` 收敛
- [x] 原生 Win32 全屏辅助线，当前区绿色、其它区白色，点击穿透
- [x] 多份配置，不同游戏分开存；100% 兼容旧版 `configs/*.json`、`active_config.json`、`ui_lang.json` 及旧 `layouts.json` 自动迁移
- [x] 中英文界面切换；语言保存在 `ui_lang.json`（默认中文）

## 环境要求与快速上手

### 环境要求

- **直接使用 SDK DLL / Demo EXE**：Windows 10/11（无需安装任何运行时）。Demo GUI 模式下如需全局热键和游戏窗口移鼠，会自动弹出 UAC 申请管理员权限（命令行或 `--no-admin` 可跳过提权）。
- **源码编译**：[Rust](https://www.rust-lang.org/) 1.80+（stable 工具链）；也可以直接下载 GitHub Releases / Actions 产物。
- 非 Windows 平台可编译并使用无头 SDK 进行网格计算与配置编辑（也可编译 `demo-gui`），全局热键与系统移鼠为 Windows 专属。

### Demo 快速开始（制作配置与体验功能）

1. 打开 [Releases](https://github.com/giantstriker/Controller-Bagbuddy/releases) 或仓库的 **Actions → CI & Release**，按需下载：
   - 接入外部软件：下载 `Controller-Bagbuddy-SDK-<tag>-win64.zip`（含 `controller_bagbuddy.dll`、`include/bagbuddy.h`、`examples/c_ffi_demo.c`）。
   - 可视化演示与画配置：下载 `Controller-Bagbuddy-Demo-<tag>-win64.zip`，解压出 `Controller-Bagbuddy.exe`。
2. 运行 `Controller-Bagbuddy.exe`，通过 UAC（全局热键需要管理员权限）。
3. **打开截图** 或 **粘贴截图**。尽量截整屏，和游戏分辨率一致。
4. 在画布空白处拖出一个大区，填 **列**、**行**。
5. 底栏把分辨率设成游戏分辨率，或点 **用截图尺寸**。
6. 底栏点 **激活** 旁边的按键块，按下一个不跟游戏冲突的键。方向键默认已是 ←→↑↓。
7. 点底栏 **激活**（或按刚绑的键），再用方向键测试鼠标滑移；满意后点 **保存** 或 **导出**，把生成的 JSON 交给你的宿主软件使用。

## Demo 使用说明

### 划格子

1. **打开截图** 选文件，或 **粘贴截图** 读剪贴板。换图后以新图为准。
2. 空白处拖拽拉出新大区，也可以点 **新增大区**。拖内部移动，拖四角缩放。
3. 微调（未激活、且没锁时才生效）：
   - `Ctrl` + ← / ↑：右边缘或下边缘收 1 像素；`Ctrl` + → / ↓：放出 1 像素
   - 加上 `Shift`：一次 10 像素
   - `[` `]`：四边同时缩/放 2 像素
   - `{` `}`：四边同时缩/放 10 像素
4. 改 **列** / **行** 后，格子宽高按「区域宽 ÷ 列、区域高 ÷ 行」重填。
5. **格子中心**（默认）落在格心；**左上角** 落在格的左上角。差半格时先看这个。
6. 已经知道单格像素时，填好宽高，点 **按格子尺寸重算大区**，框会按「宽 × 列、高 × 行」从左上角撑开。

运行时的屏幕坐标：

```text
屏幕 x = 图像 x × (目标宽 / 截图像素宽)
屏幕 y = 图像 y × (目标高 / 截图像素高)
```

每个界面有自己的目标宽高。窗口不在屏幕左上角时，请截整屏，不要只截窗口，否则落点会偏。

### 多界面

背包、仓库、商店分成不同界面，分辨率和特征点互不影响。

- **新增界面** / **复制** / **删除**。至少留一个。复制会带上大区和特征点，切换热键是空的。
- 单击一行切换；右键 **重命名界面**。
- 行右侧按键块是「切到这个界面」的专属键。点一下，再按键。`Esc` 或右键取消，`Backspace` / `Delete` 清空。
- 底栏 **上一界面** / **下一界面** 在列表里循环。

### 跨区域链接

一个界面里可以有多块格子区（主背包、快捷栏、旁边的材料栏）。

1. 在大区上右键 → **链接区域…**，选另一块。至少要有两个大区。
2. 方向按两块的 **中心** 比较：水平差更大就算左右，垂直差更大就算上下，并写成双向链接。同一方向原来的链接会被盖掉。
3. 链接成功会自动勾上 **跨区域移动**。
4. 大区列表上能看到 `←1` `→2` 这类标记，数字是对方在列表里的序号（从 1 计）。
5. **清除本区链接** 会把本区四个方向清掉，对方指回来的也一起清。

走到边缘时：

| 跨区域移动 | 该方向有链接 | 结果 |
|------------|--------------|------|
| 开 | 有 | 进入邻区，并落到同行或同列的边上那一格 |
| 开 | 没有 | 停在边缘，不环绕 |
| 关 | — | 只在本区内环绕 |

### 特征点识色

用来识别「现在屏幕上是哪一套界面」，命中后自动切换，不用手按切换键。程序启动后就会采样，不必先激活移鼠。

1. 先载入和实机一致的截图。
2. 点该界面右侧的 **色**（已设置时按钮是绿的）。
3. **开始点选**，在右侧画布上点稳定的像素：标题栏、固定图标、不会随物品变色的底。`Esc` 或再点一次按钮停止。
4. 颜色容差默认 ±15，界面上建议 12～18。点 **保存并开启** 时，当前容差会写到本界面全部点上，并立刻存盘。
5. 右键 **色** 清空该界面的点，识色关闭。

每个点记下图像坐标和 RGB。运行时约每 0.4 秒按该界面的分辨率映射到屏幕取样（`GetPixel`）。**全部** 点都在容差内才算命中。多个界面同时命中时保持当前界面；真正切过去之后有约 1 秒冷却，避免来回跳。`feature_points` 为空就是关。

点纯白、纯黑这种到处都有的颜色，很容易误切。同一界面多点几个位置更稳。

### 移鼠

1. 底栏点按键块再按键完成绑定。`Esc` / 右键取消，`Backspace` / `Delete` 清空。单独的 Shift、Ctrl、Alt 不会被录进去。
2. **激活** 默认是空的，需要自己绑。方向键默认：←→↑↓ 移动一格，`PageUp` / `PageDown` 切换上一个 / 下一个大区。
3. 点底栏 **激活**，或按激活热键。
   - 激活时自动打开 **全局锁定**，避免框被拖走。关掉激活不会自动解锁，要改框就再点一次左侧的全局锁定。
   - 勾了 **同时绘制界面边框** 时，会铺全屏辅助线；再关激活，辅助线一起关。
4. 只有激活之后，格子方向键才会动鼠标。长按会连跳，新指令会原子抢占未走完的旧滑移轨迹，连按零粘滞。
5. **三档内置轨迹模式与落点微散布**（底栏第一列可实时切换，配置自动随 JSON 保存）：
   - **拟人极速跟手档 `human_fast`（默认）**：按 Fitts 定律自适应滑行时长（约 16～38ms），融合手腕三次贝塞尔自然微弧线、非对称最小急动度速度曲线（前段干脆加速起步、后段平缓减速瞄准）与 ~1000Hz USB 微抖动采样；全程采用亚像素残差累积 + `GetCursorPos` 闭环纯 `SendInput` 微步收敛，不调用 `SetCursorPos` 瞬移跳变。
   - **拟人自然 WindMouse 档 `human_natural`**：经典 WindMouse 重力牵引 + 随机风力物理模拟，内置目标阻尼减速圈与远距离偶发轻微过冲回拉（`<= 160` 步内平稳收敛，同样纯 `SendInput` 闭环落点）。
   - **快速直线档 `linear_fast`**：原生 8～26 步自适应直线相对位移，末尾以 `SetCursorPos` 对齐落点。
   - **落点微散布 `landing_jitter_px`（默认 `±2px`，设 `0` 精确落心）**：采用中心加权圆盘随机分布，每次停靠在目标格基准点周围 `±landing_jitter_px` 半径内自然散布，避免机械重复落于同一像素；设为 `0` 时严格命中精确格心（或左上角）。激活期间进程优先级会调高，关掉后恢复。

底栏能绑的动作：

| 底栏名称 | 作用 | 默认 |
|----------|------|------|
| 激活 | 开/关移鼠 | 空 |
| 辅助线 | 开/关全屏格子线 | 空 |
| 全局锁 | 开/关全部大区锁定 | 空 |
| 上个区域 / 下个区域 | 换当前界面里的大区，并滑到该区当前格 | PageUp / PageDown |
| 朝左/右/上/下一格 | 滑到相邻格 | ← → ↑ ↓ |
| 上一界面 / 下一界面 | 循环切换界面 | 空 |

`cell_home`（回到当前区第 1 格）、`cell_again`（再滑到当前格）同样支持通过配置 JSON 或 SDK `set_hotkey` 绑定。

辅助线是由原生 Win32 分层窗口绘制的全屏置顶格子线：当前区 `#00e676`，其它区白色。Windows 下原生点击穿透，不会挡住游戏操作。

## Demo 界面说明

### 左侧

- **打开截图** / **粘贴截图**。旁侧 **中文 / English** 可切换界面语言
- **全局锁定**：锁住全部大区。激活移鼠时会自动勾上，关掉激活后仍然勾着
- **屏幕辅助线**：手动开关全屏格子线
- **背包界面 / 层级**：列表、新增、复制、删除、界面名。每行右侧是专属切换键和 **色**
- **当前界面的大区**：列表、新增、复制、删除、大区名、列、行、格子宽高、原点、按格子尺寸重算。每行右侧 **锁定** 只锁这一块；全局锁定开着时这个勾选不可用
- **跨区域移动**：跨区总开关。开则有链接跨区、无链接卡边缘；关则环绕
- **保存** / **复制JSON** / **导出**
- **配置文件（多游戏）**：下拉选择，**切换配置**、**新建**、**另存为**、**删除**
- 下面两行绿字 / 灰字是当前格子信息和状态

### 画布

深色背景。当前大区绿框，其它大区白框，格子点按列×行和格子尺寸画出来。大区之间的链接会画箭头。

正在点选特征点时，单击画布是加采样点，不再拖框。

### 底栏

从左到右：

- **激活** 大按钮，**同时绘制界面边框**，以及下方的 **轨迹** 档位选择（拟人极速 / 拟人自然 (Wind) / 快速直线）与 **落点散布 ±px**（`0..=16`）
- **分辨率** 预设（640p 到 4K、两种超宽，对不上就是「自定义」）、宽、高、**用截图尺寸**
- **快捷键**：两行按键块，点名字右边的键再按键盘

分辨率存在当前界面上，换界面会换成那一套的宽高。

## 界面语言（中 / EN）

- 左侧 **打开截图** / **粘贴截图** 旁有 **中文 / English** 按钮，点击在中文与英文界面之间切换。
- 选择会立即刷新按钮、列表、热键栏、对话框等可见文案；窗口标题仍为 **Controller Bagbuddy**。
- 语言保存在程序目录下的 `ui_lang.json`（与 EXE 同级），内容形如 `{"lang": "zh"}` 或 `{"lang": "en"}`。
- **默认中文**（`zh`）：文件不存在或内容非法时按中文启动。
- 配置文件、热键绑定、布局数据不受语言切换影响。

## 配置说明

一套配置一个文件：`configs/<名字>.json`。当前用哪一套写在 `active_config.json`：

```json
{ "active": "2" }
```

仓库里带了两份样例：`configs/2.json` 是单区空配置，`configs/default.json` 里有跨区链接和特征点。现在生效的是 `2`。

左侧操作：

- **保存**：写入当前这份，并记到 `active_config.json`。同时会在程序目录写一份 `hotkeys.json`，给旧版本兼容，仓库不用提交它
- **复制JSON**：整份配置进剪贴板
- **导出**：另存到任意路径，不切换当前配置
- **切换配置**：下拉选好再点；如果下拉里还是当前这份，会再问一次名字。切换前可以选择是否保存
- **新建**：一份默认背包（1920×1080、一个 10×5 的默认大区、默认热键）
- **另存为**：把当前内容存成新名字并切过去。同名会问是否覆盖
- **删除**：至少留一份。删掉当前这份后会切到剩下的第一份

退出窗口时会自动保存当前配置。名字里的 `\ / : * ? " < > |` 会被换成下划线。

只有 `configs/` 里一个 json 都没有时，才会把旧的根目录 `layouts.json` / `hotkeys.json` 迁进 `configs/default.json`。目录里已经有文件时不会动旧文件。

结构（与旧版 100% 兼容）：

```json
{
  "layouts": [
    {
      "name": "背包",
      "switch_key": "d",
      "res_w": "1920",
      "res_h": "1080",
      "feature_points": [
        { "x": 884.23, "y": 333.14, "r": 248, "g": 248, "b": 248, "tol": 15 }
      ],
      "regions": [
        {
          "name": "区域1",
          "rx1": 40, "ry1": 40, "rx2": 440, "ry2": 280,
          "cols": 10, "rows": 5,
          "cell_w": "40", "cell_h": "48",
          "origin": "center",
          "locked": false,
          "link_left": null, "link_right": 1,
          "link_up": null, "link_down": null
        }
      ]
    }
  ],
  "hotkeys": {
    "cell_left": "left",
    "cell_right": "right",
    "cell_up": "up",
    "cell_down": "down",
    "prev_region": "prior",
    "next_region": "next",
    "toggle_mouse": "",
    "prev_layout": "",
    "next_layout": "",
    "cell_home": "",
    "cell_again": "",
    "toggle_overlay": "",
    "toggle_global_lock": ""
  },
  "cross_region": false,
  "mouse_motion": {
    "mode": "human_fast",
    "landing_jitter_px": 2,
    "duration_scale": 1.0,
    "arc_intensity": 1.0
  }
}
```

| 字段 | 含义 |
|------|------|
| `switch_key` | 切到该界面的键，空字符串表示没绑 |
| `res_w` / `res_h` | 该界面的目标分辨率，字符串 |
| `rx1,ry1,rx2,ry2` | 大区在截图上的像素框 |
| `origin` | `center` 或 `topleft` |
| `link_*` | 同一界面里目标大区的下标，从 0 计；`null` 为无 |
| `feature_points[].tol` | 单通道容差，0–255 |
| `hotkeys` 的值 | 兼容键名小写：`left`、`prior`（PageUp）、`next`（PageDown）、`f10`、`a` |
| `cross_region` | 跨区域移动总开关 |
| `mouse_motion` | 可选移鼠轨迹配置（旧配置缺省时自动按默认值加载）：`mode`（`"human_fast"` 默认 / `"human_natural"` / `"linear_fast"`）、`landing_jitter_px`（落点微散布半径 `0..=32`，默认 `2`，设 `0` 精确落心）、`duration_scale`（时长倍率 `0.25..=4.0`，默认 `1.0`）、`arc_intensity`（弧度强度 `0.0..=2.5`，默认 `1.0`） |

旧字段 `region_left` / `region_right` / `region_up` / `region_down` 读进来后会自动迁移并清掉，不再参与移鼠。

## 构建与测试

### 本地 Cargo 命令

```bash
# 1. 默认零 GUI 超轻量 SDK：测试、静态检查、运行示例与构建 C ABI DLL
cargo test
cargo clippy --all-targets -- -D warnings
cargo run --example rust_sdk_demo
cargo build --release --lib
# 无头 SDK DLL 产物：target/release/controller_bagbuddy.dll

# 2. 交互式可视化 Demo GUI（按需开启 --features demo-gui，也兼容 --features gui）
cargo run --release --features demo-gui
cargo build --release --features demo-gui --bin Controller-Bagbuddy
# Demo EXE 产物：target/release/Controller-Bagbuddy.exe

# 验证 Demo GUI 特性下的测试与静态检查
cargo test --features demo-gui
cargo clippy --features demo-gui --all-targets -- -D warnings
```

### GitHub Actions 云端双产物自动构建

仓库已内置 [`.github/workflows/ci.yml`](.github/workflows/ci.yml)，在 `windows-latest` 上分别校验与构建 **SDK** 与 **Demo**：

- 每次推送到 `main`、发起 PR 或手动触发 `workflow_dispatch`，自动运行默认 SDK 与 `--features demo-gui` 双轨 `clippy`、`cargo test` 与 `rust_sdk_demo` 示例，分别上传：
  - `Controller-Bagbuddy-SDK-win64`（零 GUI `controller_bagbuddy.dll`、`controller_bagbuddy.dll.lib`、`include/bagbuddy.h`、`examples/c_ffi_demo.c`、`README.md`）
  - `Controller-Bagbuddy-Demo-win64`（`Controller-Bagbuddy.exe`、`configs/`、`active_config.json`）
- 推送 `v*` 标签（如 `v2.1.0`）时，自动打包并发布双压缩包 `Controller-Bagbuddy-SDK-<tag>-win64.zip` 与 `Controller-Bagbuddy-Demo-<tag>-win64.zip` 到 GitHub Releases。

## 目录结构

| 路径 | 作用 |
|------|------|
| `Cargo.toml` / `build.rs` / `app.manifest` | SDK-first 工程配置（`default = []`，可选 `demo-gui`）、Release 体积优化、Windows 图标与清单 |
| `src/lib.rs` | SDK 库入口与核心类型重导出 |
| `src/trajectory.rs` | 零外部依赖拟人轨迹规划器（`HumanFast` / `HumanNatural` WindMouse / `LinearFast` 与中心加权圆盘落点微散布） |
| `src/api.rs` | 零 GUI 可嵌入 Rust SDK（`BagbuddyEngine` / `BagbuddyCallbacks`） |
| `src/ffi.rs` | C ABI / FFI 动态库导出（27 个空指针与 panic 安全函数） |
| `src/cli.rs` | 无头 CLI 与逐行 JSON-RPC 标准输入输出桥接 |
| `src/main.rs` | 可执行文件入口（CLI 参数分发；启用 `demo-gui` 时启动可视化 Demo） |
| `src/model.rs` / `src/config.rs` / `src/keys.rs` / `src/i18n.rs` | 网格模型、配置持久化、热键归一化与双语文案 |
| `src/platform/` / `src/overlay.rs` / `src/workers.rs` | 原生 Win32 移鼠/取色、点击穿透辅助线与后台轮询线程（剪贴板/图像解码仅在 `demo-gui` 编译） |
| `src/app.rs` / `src/ui/` | 可选交互式 Demo 编辑器（仅在 `demo-gui` / `gui` 特性启用时编译） |
| `include/bagbuddy.h` | C / C++ 外部集成头文件 |
| `examples/rust_sdk_demo.rs` | 可运行的零 GUI Rust SDK 集成示例 |
| `examples/c_ffi_demo.c` | C ABI DLL 集成调用示例 |
| `tests/core_tests.rs` / `tests/guardrail_tests.rs` | 核心模型、配置迁移、SDK、C ABI FFI、JSON-RPC 与边界防回归测试 |
| `.github/workflows/ci.yml` | GitHub Actions 双轨校验与 SDK / Demo 双包发布流水线 |
| `backpack_tool.ico` / `bagbuddy-icon-*.png` | Demo EXE 图标与文档标志 |
| `configs/default.json` / `configs/2.json` / `active_config.json` | 样例配置与当前激活配置名 |
| `ui_lang.json` | Demo 界面语言（`zh` / `en`），默认中文；生成在 EXE 同级目录 |
| `README.md` / `README.zh-CN.md` | 项目中英文双语说明文档 |

## 常见问题

**点了 UAC 取消，Demo 窗口闪一下没了。**  
桌面模式全局热键需要管理员权限。重新打开并允许提权即可；若仅需无头计算或通过管道集成，命令行传入 `--no-admin` 或使用 `--json-rpc --no-admin`。

**热键没反应。**  
确认是提权后的那个进程。底栏如果停在「按键…」，先 `Esc` 退出录键。修饰键本身不能当热键。和游戏用了同一个键就改绑，比如小键盘或 `F10`。

**激活了，鼠标不动，或飞到屏幕外面。**  
先看大区的列、行是不是 0。再对一下目标分辨率和截图尺寸：只截了窗口、或者游戏不在屏幕左上角，都会偏。落点差大约半格时，把原点在 **格子中心** 和 **左上角** 之间换一下。

**辅助线挡住操作。**  
Windows 下原生分层窗口辅助线是点击穿透的。不想看就取消 **同时绘制界面边框**，或关掉 **屏幕辅助线**。

**走到边缘不进旁边的区。**  
右键 **链接区域…**。看列表上的箭头是不是指到你要的那块——方向按中心位置算，不按你命名的上下左右。**跨区域移动** 要勾着；关掉之后只会在本区里绕圈。

**识色不切换，或者两个界面来回跳。**  
点要落在不随物品变化的地方，几个点必须同时对上。容差先用 12～18。该界面的 `res_w` / `res_h` 要和实机一致，否则取样点会错位。颜色太常见就多加几个点，或者换更有区分度的位置。切换后约 1 秒内不会再切。

**框拖不动，方向键微调也没反应。**  
全局锁定或这一区的 **锁定** 开着。激活移鼠时会自动打开全局锁定，关掉激活之后锁还在，需要再点左侧 **全局锁定** 取消。

**如何在其他语言（Rust / C / C++ / C# / Python / Node.js）里集成？**  
- Rust 项目直接依赖 `controller-bagbuddy`（默认零 GUI 极简依赖）。
- C / C++ / C# / Python / Node.js 高性能内嵌直接加载 `controller_bagbuddy.dll`（配 `include/bagbuddy.h` 与 `examples/c_ffi_demo.c`）。
- 轻量脚本 / Electron 应用可直接启动 `Controller-Bagbuddy.exe --json-rpc --no-admin` 通过 stdin/stdout 交互。

**直接 `cargo run` 提示未启用 `demo-gui`？**  
仓库已切换为 **SDK-first**，默认特性为空以保证极小依赖体积。启动可视化 Demo 请运行 `cargo run --release --features demo-gui`，或在无头模式下使用 `--json-rpc` / `--headless` / `--dump-json`。

**换了一版，配置找不着。**  
看程序所在目录的 `configs/` 和 `active_config.json`，不是看仓库里的样例。只有配置目录是空的，才会自动迁入旧的 `layouts.json`。

## 许可证

仓库里没有 LICENSE 文件，也没有选定开源协议。代码按本地工具公开在这里，使用和再分发前请自己判断；拿去对游戏用时，遵守那个游戏的用户协议。

---

<details>
<summary><strong>English</strong></summary>

<img src="bagbuddy-icon-256.png" alt="Controller Bagbuddy" width="128">

**Ultra-lightweight inventory/grid navigation SDK** (zero-GUI by default, 100% pure Rust) built for host software that needs grid math, cross-region stepping, color-probe layout detection, and smooth Win32 cursor gliding. The release executable (`Controller-Bagbuddy.exe`, compiled with `--features demo-gui`) serves as the **Interactive Visual Demo & Config Authoring Tool** for drawing regions, picking color probes, testing glides, and exporting standard `configs/*.json` profiles for your host application.

## SDK Positioning & 3 Integration Paths

Controller Bagbuddy is **SDK-first**: with `default = []`, compiling the crate pulls **only `serde`, `serde_json`, and `windows-sys` (on Windows)**—zero `egui`/`eframe`/`rfd`, zero image codecs, and zero clipboard bloat.

1. **Rust Crate SDK (Zero-GUI by Default)**: Depend directly on `controller-bagbuddy` and embed `BagbuddyEngine` + `BagbuddyCallbacks`.
2. **Ultra-Tiny C ABI DLL (`controller_bagbuddy.dll` + `include/bagbuddy.h`)**: 27 null-safe, `catch_unwind`-guarded `extern "C"` functions for C, C++, C#, Python (`ctypes`), Node.js (`koffi`/`ffi-napi`), etc.
3. **JSON-RPC Stdio Bridge (`--json-rpc`) & Headless CLI (`--headless` / `--dump-json`)**: Drive the engine over newline-delimited JSON stdin/stdout from any language or Electron/script host.

> **Dual Release Packages**:
> - **`Controller-Bagbuddy-SDK-<tag>-win64.zip`**: Headless zero-GUI `controller_bagbuddy.dll` (+ `.dll.lib` import library), `include/bagbuddy.h`, `examples/c_ffi_demo.c`, and `README.md`.
> - **`Controller-Bagbuddy-Demo-<tag>-win64.zip`**: Interactive Visual Demo `Controller-Bagbuddy.exe` (`--features demo-gui`) with sample `configs/` and `active_config.json`.

### 1. Rust Crate SDK (Zero-GUI by Default)

```toml
[dependencies]
controller-bagbuddy = { git = "https://github.com/giantstriker/Controller-Bagbuddy" }
```

See the full runnable example in [`examples/rust_sdk_demo.rs`](examples/rust_sdk_demo.rs) (`cargo run --example rust_sdk_demo`):

```rust
use controller_bagbuddy::{
    BagbuddyCallbacks, BagbuddyEngine, MouseTrajectoryMode, StepOutcome,
};
use std::sync::Arc;

struct MyHooks;
impl BagbuddyCallbacks for MyHooks {
    fn on_cell_moved(&self, region_idx: usize, cell_idx: usize, sx: i32, sy: i32) {
        println!("region={region_idx} cell={cell_idx} -> ({sx}, {sy})");
    }
}

fn main() -> Result<(), String> {
    let mut engine = BagbuddyEngine::new(".");
    engine.set_callbacks(Some(Arc::new(MyHooks)));
    engine.set_image_size(Some((1920, 1080)));
    engine.set_cross_region(true);
    engine.set_trajectory_mode(MouseTrajectoryMode::HumanFast);
    engine.set_landing_jitter_px(2); // ±2 px human landing jitter (0 = exact cell center)

    if let StepOutcome::Moved { region_idx, cell_index, .. } = engine.step(1, 0) {
        println!("Moved to region {region_idx}, cell {cell_index}");
    }
    let _json = engine.export_json()?;
    Ok(())
}
```

### 2. Ultra-Tiny C ABI DLL (`controller_bagbuddy.dll` + `include/bagbuddy.h`)

Build locally via `cargo build --release --lib` or download `Controller-Bagbuddy-SDK-<tag>-win64.zip`. See [`examples/c_ffi_demo.c`](examples/c_ffi_demo.c) for a complete standalone C caller:

- Lifecycle: `bagbuddy_create`, `bagbuddy_create_from_json`, `bagbuddy_destroy`, `bagbuddy_version`
- Profiles & JSON: `bagbuddy_load_profile`, `bagbuddy_save_profile`, `bagbuddy_export_json`, `bagbuddy_free_string`
- Layouts & regions: `bagbuddy_layout_count`, `bagbuddy_current_layout`, `bagbuddy_switch_layout`, `bagbuddy_region_count`, `bagbuddy_current_region`, `bagbuddy_select_region`
- Navigation & runtime: `bagbuddy_set_image_size`, `bagbuddy_set_cross_region`, `bagbuddy_set_mouse_active`, `bagbuddy_set_overlay`, `bagbuddy_step`, `bagbuddy_move_to_current`, `bagbuddy_get_current_point`, `bagbuddy_detect_layout`
- Trajectory & landing jitter: `bagbuddy_set_trajectory_mode`, `bagbuddy_get_trajectory_mode`, `bagbuddy_set_landing_jitter`, `bagbuddy_get_landing_jitter`, `bagbuddy_set_motion_params` (mode constants: `BAGBUDDY_TRAJECTORY_HUMAN_FAST = 1` [default], `BAGBUDDY_TRAJECTORY_HUMAN_NATURAL = 2`, `BAGBUDDY_TRAJECTORY_LINEAR_FAST = 0`)

```c
#include "bagbuddy.h"
#include <stdio.h>

int main(void) {
    BagbuddyHandle *h = bagbuddy_create_from_json(json_text);
    if (!h) return 1;
    bagbuddy_set_image_size(h, 1920, 1080);
    bagbuddy_set_motion_params(h, BAGBUDDY_TRAJECTORY_HUMAN_FAST, 2, 1.0, 1.0);
    BagbuddyStepResult r = bagbuddy_step(h, 1, 0);
    printf("status=%d region=%zu cell=%zu screen=(%d,%d)\n",
           r.status, r.region_idx, r.cell_index, r.screen_x, r.screen_y);
    char *json = bagbuddy_export_json(h);
    if (json) { puts(json); bagbuddy_free_string(json); }
    bagbuddy_destroy(h);
    return 0;
}
```

Glue notes: use `[DllImport("controller_bagbuddy.dll")]` in C#, `ctypes.CDLL("./controller_bagbuddy.dll")` in Python, or `koffi`/`ffi-napi` in Node.js.

### 3. CLI / JSON-RPC Stdio Bridge

Drive the headless binary or `Controller-Bagbuddy.exe` over line-delimited JSON on stdin/stdout:

```bat
Controller-Bagbuddy.exe --version
Controller-Bagbuddy.exe --dump-json --no-admin
Controller-Bagbuddy.exe --json-rpc --no-admin --app-dir .
Controller-Bagbuddy.exe --headless --mouse --overlay
```

Supported JSON-RPC commands (optional `"id"` is echoed back): `status` (includes `"trajectory_mode"` and `"landing_jitter_px"`), `set_motion` (`{"cmd":"set_motion","mode":"human_fast","jitter_px":2,"duration_scale":1.0,"arc_intensity":1.0}`), `load_profile`, `save_profile`, `list_profiles`, `switch_layout`, `select_region`, `step`, `move_to_current`, `get_point`, `set_mouse`, `set_overlay`, `set_cross_region`, `set_image_size`, `detect_layout`, `export_json`, `quit`.

### Mouse Trajectory Modes & Landing Jitter

All four surfaces—Rust SDK (`set_trajectory_mode` / `set_landing_jitter_px` / `set_mouse_motion_config`), C FFI (`bagbuddy_set_motion_params`), JSON-RPC (`set_motion`), JSON profile (`"mouse_motion"` block, optional & backwards-compatible), and the Demo UI bottom bar (**Motion** dropdown + **Jitter ±px** `0..=16` control)—share 3 built-in trajectory modes and center-weighted landing jitter:

- **`human_fast` (Default — Human Fast)**: Fitts-law adaptive duration (~16–38 ms), subtle cubic Bezier wrist arc, asymmetric minimum-jerk velocity profile (crisp launch + smooth deceleration tail), ~1000 Hz jittered USB intervals, fractional sub-pixel residual accumulation, and closed-loop `GetCursorPos` + pure `SendInput` micro-correction (no `SetCursorPos` teleport; preemptible on rapid key repeats).
- **`human_natural` (Human Natural — WindMouse)**: Classic WindMouse gravity + stochastic wind physics simulation with a target damping zone and occasional slight overshoot-and-pullback on long glides (converges within `<= 160` steps via closed-loop `SendInput`).
- **`linear_fast` (Linear Fast)**: Adaptive 8–26 step straight-line relative `SendInput` glide followed by `SetCursorPos` alignment.
- **`landing_jitter_px` (Default `2` — `±2 px`, set `0` for exact cell center)**: Samples a center-weighted disk offset within radius `landing_jitter_px` around the nominal cell target so repeated visits do not land on the exact same pixel; setting `0` lands on the exact computed coordinate.

## Interactive Visual Demo & Config Authoring Tool

Built with `--features demo-gui`, `Controller-Bagbuddy.exe` demonstrates every engine capability interactively and serves as the visual authoring tool to produce `configs/*.json` for host software:

- Open or paste a screenshot, drag regions, set columns/rows and cell origin (`center` / `topleft`)
- Manage multiple layouts (bag / stash / shop), each with its own target resolution and switch key
- Link regions bidirectionally by center geometry for cross-region stepping
- Pick color probes for automatic layout detection
- Test multi-mode human-like cursor glides (`human_fast` / `human_natural` / `linear_fast`), `±px` landing jitter, and the native Win32 click-through grid overlay
- Switch UI language (Chinese / English, persisted in `ui_lang.json`), save/export profiles compatible with all legacy `configs/*.json` and `layouts.json`

Screen coordinate mapping:

```text
screen x = image x × (target width / image width)
screen y = image y × (target height / image height)
```

The program only moves the cursor—it never reads game memory or injects into games.

## Build & Test

```bash
# Default zero-GUI SDK: lint, test, run example, build ultra-tiny DLL
cargo clippy --all-targets -- -D warnings
cargo test --verbose
cargo run --example rust_sdk_demo
cargo build --release --lib

# Interactive Visual Demo GUI (--features demo-gui; alias: --features gui)
cargo run --release --features demo-gui
cargo build --release --features demo-gui --bin Controller-Bagbuddy
cargo clippy --features demo-gui --all-targets -- -D warnings
cargo test --features demo-gui --verbose
```

GitHub Actions ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) lints and tests both the zero-GUI SDK and `--features demo-gui` on `windows-latest`, uploads separate `Controller-Bagbuddy-SDK-win64` and `Controller-Bagbuddy-Demo-win64` artifacts on every push/PR, and publishes both `Controller-Bagbuddy-SDK-<tag>-win64.zip` and `Controller-Bagbuddy-Demo-<tag>-win64.zip` on `v*` tags.

## Repository layout

| Path | Role |
|------|------|
| `Cargo.toml` / `build.rs` / `app.manifest` | SDK-first manifest (`default = []`, optional `demo-gui`), size-optimized release profile, Windows icon & manifest |
| `src/lib.rs` / `src/trajectory.rs` / `src/api.rs` / `src/ffi.rs` / `src/cli.rs` | Zero-GUI Rust SDK, multi-mode human trajectory planner, 27-function C ABI DLL exports, and CLI / JSON-RPC bridge |
| `src/main.rs` | Binary entry point (headless CLI by default; visual Demo when built with `--features demo-gui`) |
| `src/model.rs` / `src/config.rs` / `src/keys.rs` / `src/i18n.rs` | Grid math, profile storage, key normalization, and bilingual i18n |
| `src/platform/` / `src/overlay.rs` / `src/workers.rs` | Win32 cursor/pixel ops, click-through overlay, and background workers (clipboard/image codecs gated behind `demo-gui`) |
| `src/app.rs` / `src/ui/` | Optional `egui`/`eframe` interactive visual Demo (`demo-gui` / `gui` feature) |
| `include/bagbuddy.h` | C / C++ header for `controller_bagbuddy.dll` |
| `examples/rust_sdk_demo.rs` / `examples/c_ffi_demo.c` | Runnable Rust SDK and C FFI integration examples |
| `tests/core_tests.rs` / `tests/guardrail_tests.rs` | Core, SDK, C ABI FFI, JSON-RPC, and regression guardrail test suites |
| `.github/workflows/ci.yml` | Dual SDK + Demo CI & tag release workflow |
| `configs/` / `active_config.json` | Sample profiles and active profile pointer |

## FAQ

**Running `cargo run` says `demo-gui` is not enabled.**  
The crate is SDK-first (`default = []`). Pass `--features demo-gui` to run the interactive visual Demo, or pass `--json-rpc` / `--headless` / `--dump-json` for headless CLI usage.

**The Demo window closes after I cancel UAC.**  
Global hotkeys over elevated games require administrator privileges. Re-launch and accept UAC, or pass `--no-admin` for CLI / JSON-RPC integration.

**How do I integrate into Rust / C / C++ / C# / Python / Node.js?**  
Use the Rust crate directly (zero GUI dependencies by default), load `controller_bagbuddy.dll` with `include/bagbuddy.h` and `examples/c_ffi_demo.c`, or spawn `Controller-Bagbuddy.exe --json-rpc --no-admin` for line-delimited JSON IPC.

## License

There is no LICENSE file and no chosen open-source license. The source is published here as a local tool. Decide for yourself before you reuse or redistribute it, and follow the game’s terms if you point it at one.

</details>
