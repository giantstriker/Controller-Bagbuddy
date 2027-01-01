# Controller Bagbuddy

<img src="bagbuddy-icon-256.png" alt="Controller Bagbuddy" width="128">

界面默认中文。软件左侧点 **中文 / English** 可切换界面语言。

英文说明在文末折叠区，点开即可在本页阅读，不用跳到别的文件。

根据截图划分背包格子，热键极快滑动鼠标定位。**100% 原生 Rust 重写**（零 Python / Pillow / PyInstaller 依赖），同时提供桌面 GUI、可嵌入 Rust SDK、C ABI 动态库与 JSON-RPC 命令行桥接。

## 项目简介

在背包、仓库、商店这类格子界面上截一张图，把大区框出来，填上列和行。激活之后，方向热键会把鼠标滑到相邻格子上，用来对准，不代替你点击。

坐标按「截图左上角 = 屏幕左上角」换算。全屏或无边框、截图和目标分辨率一致时最准。程序只动光标，不读物品、不注入游戏。

本项目现已完全迁移为 **100% 纯 Rust** 原生实现：

- **零外部运行时**：告别 Python、Tkinter、Pillow 与 PyInstaller，单文件原生 Windows EXE 开箱即用。
- **极致体积优化**：Release 构建启用 `opt-level = "z"`、`lto = true`、`codegen-units = 1`、`panic = "abort"`、`strip = true`，并将 `egui` / `eframe` / `rfd` 设为可选特性；无头 SDK 模式下零 GUI 依赖。
- **原生 Win32 穿透覆盖层**：通过原生 GDI / 分层窗口实现全屏置顶、点击穿透辅助线，极低 CPU 与内存占用。
- **100% 配置兼容**：完全兼容旧版 `configs/*.json`、`active_config.json`、`ui_lang.json`，以及旧根目录 `layouts.json` / `hotkeys.json` 自动迁移。
- **三大外部集成接口**：既可作为独立桌面工具运行，也能通过 **Rust Crate SDK**、**C ABI DLL（`controller_bagbuddy.dll` + `include/bagbuddy.h`）** 或 **CLI / JSON-RPC 标准输入输出模式** 轻松胶水接入任意第三方软件。

## 功能特性

- [x] 打开截图或从剪贴板粘贴，拖拽划分大区
- [x] 按列、行自动算格子；落点可选格子中心或左上角
- [x] 多套界面（背包 / 仓库 / 商店），各自分辨率和切换热键
- [x] 大区按中心位置双向链接，走到边缘可以跨区
- [x] 特征点识色，屏幕上的界面变了就自动切布局
- [x] 热键移鼠：短距离多步 `SendInput` 滑动，最后 `SetCursorPos` 校正落点
- [x] 原生 Win32 全屏辅助线，当前区绿色、其它区白色，点击穿透
- [x] 多份配置，不同游戏分开存
- [x] 中英文界面切换；语言保存在 `ui_lang.json`（默认中文）
- [x] 三种外部集成方式：Rust Crate SDK / C ABI DLL / CLI JSON-RPC

## 环境要求

- **直接使用 EXE**：Windows 10/11（无需安装任何运行时）。桌面 GUI 模式下如需全局热键和游戏窗口移鼠，程序会自动弹出 UAC 申请管理员权限（命令行或 `--no-admin` 可跳过提权）。
- **源码编译**：[Rust](https://www.rust-lang.org/) 1.80+（stable 工具链）；也可以直接使用 GitHub Actions 云端自动构建产物，无需在本地保留编译缓存。
- 非 Windows 平台可编译并打开 GUI 编辑器或使用无头 SDK 计算网格与配置，全局热键与系统移鼠为 Windows 专属。

## 快速开始

1. 打开 [Releases](https://github.com/giantstriker/Controller-Bagbuddy/releases) 或仓库的 **Actions → CI & Release**，下载最新的 Windows 构建包，解压出 `Controller-Bagbuddy.exe`（如需 C/C#/Python 胶水集成，包内同时附带 `controller_bagbuddy.dll` 与 `include/bagbuddy.h`）。
2. 运行 `Controller-Bagbuddy.exe`，通过 UAC（全局热键需要管理员权限）。
3. **打开截图** 或 **粘贴截图**。尽量截整屏，和游戏分辨率一致。
4. 在画布空白处拖出一个大区，填 **列**、**行**。
5. 底栏把分辨率设成游戏分辨率，或点 **用截图尺寸**。
6. 底栏点 **激活** 旁边的按键块，按下一个不跟游戏冲突的键。方向键默认已是 ←→↑↓。
7. 点底栏 **激活**（或按刚绑的键），再用方向键把鼠标滑到格子上。

要从源码编译或接入自己的软件，见下方「外部软件集成（SDK / C ABI / JSON-RPC）」与「构建与测试」。

## 外部软件集成（SDK / C ABI / JSON-RPC）

Controller Bagbuddy 将网格计算、跨区导航、多配置管理、特征点识色、平滑移鼠与屏幕辅助线完全解耦为无头核心引擎，提供 **3 种集成方式** 供外部软件调用：

### 方式一：Rust Crate SDK（零 GUI 极简依赖）

在你的 `Cargo.toml` 中关闭默认 `gui` 特性，即可零 `egui`/`eframe` 依赖地嵌入 `BagbuddyEngine` 与事件回调 `BagbuddyCallbacks`：

```toml
[dependencies]
controller-bagbuddy = { git = "https://github.com/giantstriker/Controller-Bagbuddy", default-features = false }
```

```rust
use controller_bagbuddy::{BagbuddyCallbacks, BagbuddyEngine, Layout, Region, StepOutcome};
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

    // 查询或修改布局/大区/跨区链接
    let _ = engine.switch_layout(0);
    engine.set_image_size(Some((1920, 1080)));
    engine.set_cross_region(true);

    // 计算当前格屏幕坐标并向右步进一格（mouse_on 为 false 时仅计算不移动真实鼠标）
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

    // 导出或保存配置
    let json = engine.export_json()?;
    println!("导出字节数: {}", json.len());
    Ok(())
}
```

常用方法：`new`、`from_json`、`export_json`、`load_profile`、`save_profile`、`list_profiles`、`layouts`、`current_layout`、`switch_layout`、`add_layout`、`regions`、`current_region`、`select_region`、`add_region`、`link_regions`、`clear_region_links`、`set_cross_region`、`set_global_lock`、`set_image_size`、`current_screen_point`、`step`、`move_to_current`、`set_mouse_active`、`set_overlay`、`detect_layout_once`、`start_workers`、`stop_workers`、`poll_events`、`set_language`、`set_hotkey`。

### 方式二：C ABI / FFI 动态库（C / C++ / C# / Python / Node）

Release 构建会自动生成原生动态库 `controller_bagbuddy.dll` 与配套 C/C++ 头文件 `include/bagbuddy.h`。所有导出函数均内置空指针防护与 `catch_unwind` 异常隔离：

- 生命周期：`bagbuddy_create`、`bagbuddy_create_from_json`、`bagbuddy_destroy`、`bagbuddy_version`
- 配置读写：`bagbuddy_load_profile`、`bagbuddy_save_profile`、`bagbuddy_export_json`、`bagbuddy_free_string`
- 布局与大区：`bagbuddy_layout_count`、`bagbuddy_current_layout`、`bagbuddy_switch_layout`、`bagbuddy_region_count`、`bagbuddy_current_region`、`bagbuddy_select_region`
- 导航与控制：`bagbuddy_set_image_size`、`bagbuddy_set_cross_region`、`bagbuddy_set_mouse_active`、`bagbuddy_set_overlay`、`bagbuddy_step`、`bagbuddy_move_to_current`、`bagbuddy_get_current_point`、`bagbuddy_detect_layout`

C 调用示例：

```c
#include "bagbuddy.h"
#include <stdio.h>

int main(void) {
    BagbuddyHandle *h = bagbuddy_create(".");
    if (!h) return 1;

    BagbuddyPoint pt = bagbuddy_get_current_point(h);
    printf("version=%s point=(%d,%d) valid=%u\n", bagbuddy_version(), pt.x, pt.y, pt.valid);

    BagbuddyStepResult step = bagbuddy_step(h, 1, 0);
    printf("status=%d region=%zu cell=%zu screen=(%d,%d)\n",
           step.status, step.region_idx, step.cell_index, step.screen_x, step.screen_y);

    char *json = bagbuddy_export_json(h);
    if (json) {
        puts(json);
        bagbuddy_free_string(json);
    }

    bagbuddy_destroy(h);
    return 0;
}
```

Python `ctypes` 快速胶水示例：

```python
import ctypes

lib = ctypes.CDLL("./controller_bagbuddy.dll")
lib.bagbuddy_create.argtypes = [ctypes.c_char_p]
lib.bagbuddy_create.restype = ctypes.c_void_p
lib.bagbuddy_destroy.argtypes = [ctypes.c_void_p]
lib.bagbuddy_version.restype = ctypes.c_char_p

h = lib.bagbuddy_create(b".")
print("Bagbuddy DLL:", lib.bagbuddy_version().decode())
lib.bagbuddy_destroy(h)
```

### 方式三：CLI 与 JSON-RPC 标准输入输出桥接

`Controller-Bagbuddy.exe` 原生支持无头命令行参数，任何支持子进程管道的语言（Python / Node.js / Electron / C# / AutoHotkey 等）都可通过 `--json-rpc` 直接驱动：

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
{"cmd":"step","dcol":1,"drow":0,"id":6}
{"cmd":"get_point","id":7}
{"cmd":"move_to_current","id":8}
{"cmd":"set_mouse","on":false,"id":9}
{"cmd":"set_overlay","on":false,"id":10}
{"cmd":"detect_layout","id":11}
{"cmd":"list_profiles","id":12}
{"cmd":"load_profile","name":"default","id":13}
{"cmd":"save_profile","id":14}
{"cmd":"export_json","id":15}
{"cmd":"quit","id":16}
```

典型响应示例：

```json
{"cmd":"step","id":6,"ok":true,"outcome":"moved","point":{"valid":true,"x":100,"y":64},"region_idx":0,"cell_index":1,"switched_region":false}
```

## 使用说明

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
4. 只有激活之后，格子方向键才会动鼠标。长按会连跳。
5. 移动方式：`SendInput` 做多步相对位移（近处约 8 步，远处约 26 步），最后 `SetCursorPos` 对齐。总时长大约十几毫秒，看起来是很快划过去，不是瞬间瞬移。激活期间进程优先级会调高，关掉后恢复。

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

## 界面说明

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

- **激活** 大按钮，以及 **同时绘制界面边框**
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
  "cross_region": false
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

旧字段 `region_left` / `region_right` / `region_up` / `region_down` 读进来后会自动迁移并清掉，不再参与移鼠。

## 构建与测试

### 本地 Cargo 命令

```bash
# 运行桌面 GUI（Release 优化版）
cargo run --release

# 编译 Release 产物（同时生成 EXE 与 C ABI DLL）
cargo build --release
# 产物位置：
#   target/release/Controller-Bagbuddy.exe
#   target/release/controller_bagbuddy.dll

# 运行完整单元与集成测试（包含 SDK / FFI / JSON-RPC）
cargo test

# 验证零 GUI 极简无头 SDK 编译与测试
cargo test --no-default-features
```

### GitHub Actions 云端自动构建

仓库已内置 [`.github/workflows/ci.yml`](.github/workflows/ci.yml)，在 `windows-latest` 上自动完成全量构建与测试，**普通用户无需配置 Rust 本地编译环境或保留本地编译缓存**：

- 每次推送到 `main`、发起 PR 或手动触发 `workflow_dispatch`，自动运行 `cargo test`、`cargo test --no-default-features`、`cargo build --release` 与 CLI 冒烟测试，并上传包含 `Controller-Bagbuddy.exe`、`controller_bagbuddy.dll` 与 `include/bagbuddy.h` 的构建产物。
- 推送 `v*` 标签（如 `v2.0.0`）时，自动打包 `Controller-Bagbuddy-<tag>-win64.zip` 并发布到 GitHub Releases。

## 目录结构

| 路径 | 作用 |
|------|------|
| `Cargo.toml` / `build.rs` / `app.manifest` | Rust 工程配置、Release 体积优化、Windows 图标与清单嵌入 |
| `src/main.rs` | 可执行文件入口（CLI 参数分发、UAC 提权与 GUI 启动） |
| `src/lib.rs` | 库入口与核心 SDK 类型重导出 |
| `src/api.rs` | 零 GUI 可嵌入 Rust SDK（`BagbuddyEngine` / `BagbuddyCallbacks`） |
| `src/ffi.rs` | C ABI / FFI 动态库导出（22 个空指针与 panic 安全函数） |
| `src/cli.rs` | 无头 CLI 与逐行 JSON-RPC 标准输入输出桥接 |
| `src/model.rs` / `src/config.rs` / `src/keys.rs` / `src/i18n.rs` | 网格模型、配置持久化、热键归一化与双语文案 |
| `src/platform/` / `src/overlay.rs` / `src/workers.rs` | 原生 Win32 移鼠/取色、点击穿透辅助线与后台轮询线程 |
| `src/app.rs` / `src/ui/` | `egui`/`eframe` 桌面编辑器（仅在 `gui` 特性启用时编译） |
| `include/bagbuddy.h` | C / C++ 外部集成头文件 |
| `tests/core_tests.rs` | 核心模型、配置迁移、SDK、C ABI FFI 与 JSON-RPC 集成测试 |
| `.github/workflows/ci.yml` | GitHub Actions 自动测试、产物上传与标签发布流水线 |
| `backpack_tool.ico` / `bagbuddy-icon-*.png` | EXE 图标与文档标志 |
| `configs/default.json` / `configs/2.json` / `active_config.json` | 样例配置与当前激活配置名 |
| `ui_lang.json` | 界面语言（`zh` / `en`），默认中文；生成在 EXE 同级目录 |
| `README.md` / `README.zh-CN.md` | 项目中英文双语说明文档 |

## 常见问题

**点了 UAC 取消，窗口闪一下没了。**  
桌面模式全局热键需要管理员权限。重新打开并允许提权即可；若仅需无头计算或编辑，命令行可传入 `--no-admin` 或使用 `--json-rpc --no-admin`。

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

**如何在其他语言（Python / C# / Node.js / C++）里集成？**  
推荐两条路：脚本/Electron 应用直接启动 `Controller-Bagbuddy.exe --json-rpc --no-admin` 通过标准输入输出发 JSON 命令；高性能原生或桌面客户端直接加载 `controller_bagbuddy.dll`（参考 `include/bagbuddy.h`）。

**换了一版，配置找不着。**  
看程序所在目录的 `configs/` 和 `active_config.json`，不是看仓库里的样例。只有配置目录是空的，才会自动迁入旧的 `layouts.json`。

## 许可证

仓库里没有 LICENSE 文件，也没有选定开源协议。代码按本地工具公开在这里，使用和再分发前请自己判断；拿去对游戏用时，遵守那个游戏的用户协议。

---

<details>
<summary><strong>English</strong></summary>

<img src="bagbuddy-icon-256.png" alt="Controller Bagbuddy" width="128">

Map inventory cells from a screenshot, then glide the cursor onto them with hotkeys. **100% native Rust rewrite** (zero Python / Pillow / PyInstaller), shipping as a standalone Windows desktop app, an embeddable zero-GUI Rust SDK, a C ABI DLL, and a CLI JSON-RPC bridge.

## Overview

Screenshot a bag, stash, or shop grid, draw the regions, and set columns and rows. After you activate, arrow hotkeys slide the mouse onto the next cell so you can aim. The app does not click for you.

Screen position is `image pixel × (target resolution / image size)`, with the screenshot’s top-left treated as the screen’s top-left. Fullscreen or borderless, with the screenshot taken at the same resolution as the game, is the case that lands correctly. The program only moves the cursor. It does not read items or inject into the game.

Key highlights of the **100% pure Rust** architecture:

- **Zero runtime dependencies**: No Python, Tkinter, Pillow, or PyInstaller—just a single native Windows executable.
- **Aggressive binary size optimization**: Release profile uses `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, and `strip = true`. GUI crates (`egui`, `eframe`, `rfd`) are gated behind the optional `gui` feature so headless SDK users pull zero GUI dependencies.
- **Native Win32 click-through overlay**: Hardware-lightweight layered Win32 GDI grid overlay that stays topmost and click-through.
- **Full backward compatibility**: Seamlessly reads and writes existing `configs/*.json`, `active_config.json`, `ui_lang.json`, and migrates legacy root `layouts.json` / `hotkeys.json`.
- **Three integration interfaces**: Embed directly via the **Rust Crate SDK**, link via the **C ABI DLL (`controller_bagbuddy.dll` + `include/bagbuddy.h`)**, or drive over stdio via **`--json-rpc`**.

## Features

- [x] Open a screenshot or paste one, then drag out regions
- [x] Cell size from columns and rows; aim at cell center or top-left
- [x] Several layouts (bag / stash / shop), each with its own resolution and switch key
- [x] Bidirectional links between regions, chosen from their centers, so a step off the edge can cross
- [x] Color probes that switch layout when the live UI matches
- [x] Hotkey mouse glide: short multi-step `SendInput` slide followed by `SetCursorPos` landing
- [x] Native Win32 full-screen grid overlay, green for the active region, white for the others, click-through
- [x] Named profiles so each game keeps its own file
- [x] Chinese / English UI toggle; language saved in `ui_lang.json` (default Chinese)
- [x] Three embedding modes: Rust Crate SDK / C ABI DLL / CLI JSON-RPC stdio bridge

## Requirements

- **Prebuilt EXE / DLL**: Windows 10/11 (no extra runtime needed). Desktop GUI mode prompts for UAC elevation so global hotkeys work over elevated games; CLI / `--no-admin` runs without elevation.
- **From source**: [Rust](https://www.rust-lang.org/) 1.80+ (stable toolchain). You can also grab fresh artifacts from GitHub Actions without keeping any local Cargo cache.
- On non-Windows platforms, the editor and headless SDK build and run for grid math/config editing, while global hotkeys and Win32 cursor motion are Windows-only.

## Quick start

1. Open [Releases](https://github.com/giantstriker/Controller-Bagbuddy/releases) (or **Actions → CI & Release**), download the latest Windows package, and extract `Controller-Bagbuddy.exe` (the package also includes `controller_bagbuddy.dll` and `include/bagbuddy.h`).
2. Run the EXE and accept UAC (admin is required for global hotkeys).
3. **Open screenshot** or **Paste screenshot**. A full-screen capture at the game’s resolution is the one to use.
4. Drag a region on the empty canvas and set **columns** and **rows**.
5. Set the bottom-bar resolution to the game, or click **Use screenshot size**.
6. Click the key chip next to **Activate** and press a key that does not fight the game. The arrow keys are already bound to cell steps.
7. Press **Activate**, then use the arrow hotkeys to glide onto cells.

## Integrating into External Software (SDK / C ABI / JSON-RPC)

### 1. Rust Crate SDK (Headless, Zero GUI Dependencies)

Disable default features in `Cargo.toml` to pull only the ultra-tiny headless core (`BagbuddyEngine` and `BagbuddyCallbacks`):

```toml
[dependencies]
controller-bagbuddy = { git = "https://github.com/giantstriker/Controller-Bagbuddy", default-features = false }
```

```rust
use controller_bagbuddy::{BagbuddyCallbacks, BagbuddyEngine, StepOutcome};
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

    if let StepOutcome::Moved { region_idx, cell_index, .. } = engine.step(1, 0) {
        println!("Moved to region {region_idx}, cell {cell_index}");
    }
    let _json = engine.export_json()?;
    Ok(())
}
```

### 2. C ABI / FFI (`controller_bagbuddy.dll` + `include/bagbuddy.h`)

Every release build emits `controller_bagbuddy.dll` alongside `include/bagbuddy.h`, usable from C, C++, C#, Python (`ctypes`), Node.js (`koffi` / `ffi-napi`), etc. All 22 exported `extern "C"` functions are null-pointer safe and `catch_unwind`-guarded:

- Lifecycle: `bagbuddy_create`, `bagbuddy_create_from_json`, `bagbuddy_destroy`, `bagbuddy_version`
- Profiles & JSON: `bagbuddy_load_profile`, `bagbuddy_save_profile`, `bagbuddy_export_json`, `bagbuddy_free_string`
- Layouts & regions: `bagbuddy_layout_count`, `bagbuddy_current_layout`, `bagbuddy_switch_layout`, `bagbuddy_region_count`, `bagbuddy_current_region`, `bagbuddy_select_region`
- Navigation & runtime: `bagbuddy_set_image_size`, `bagbuddy_set_cross_region`, `bagbuddy_set_mouse_active`, `bagbuddy_set_overlay`, `bagbuddy_step`, `bagbuddy_move_to_current`, `bagbuddy_get_current_point`, `bagbuddy_detect_layout`

```c
#include "bagbuddy.h"
#include <stdio.h>

int main(void) {
    BagbuddyHandle *h = bagbuddy_create(".");
    if (!h) return 1;
    BagbuddyStepResult r = bagbuddy_step(h, 1, 0);
    printf("status=%d region=%zu cell=%zu screen=(%d,%d)\n",
           r.status, r.region_idx, r.cell_index, r.screen_x, r.screen_y);
    char *json = bagbuddy_export_json(h);
    if (json) { puts(json); bagbuddy_free_string(json); }
    bagbuddy_destroy(h);
    return 0;
}
```

### 3. CLI / JSON-RPC Stdio Mode

Drive `Controller-Bagbuddy.exe` from any scripting language or host app over newline-delimited JSON on stdin/stdout:

```bat
Controller-Bagbuddy.exe --version
Controller-Bagbuddy.exe --dump-json --no-admin
Controller-Bagbuddy.exe --json-rpc --no-admin --app-dir .
Controller-Bagbuddy.exe --headless --mouse --overlay
```

Supported JSON-RPC commands (optional `"id"` is echoed back in every response): `status`, `load_profile`, `save_profile`, `list_profiles`, `switch_layout`, `select_region`, `step`, `move_to_current`, `get_point`, `set_mouse`, `set_overlay`, `set_cross_region`, `set_image_size`, `detect_layout`, `export_json`, `quit`.

## Usage

### Drawing the grid

1. **Open screenshot** loads a file. **Paste screenshot** reads the clipboard. A new image replaces the previous one.
2. Drag on empty canvas to create a region, or click **Add region**. Drag inside a region to move it; drag a corner to resize.
3. Nudges apply only while mouse mode is off and the region is unlocked:
   - `Ctrl` + Left / Up: pull the right or bottom edge in by 1 px; `Ctrl` + Right / Down: push it out by 1 px
   - Add `Shift`: 10 px
   - `[` `]`: shrink or grow all four sides by 2 px
   - `{` `}`: 10 px
4. Changing **columns** / **rows** refills cell width and height as `region size ÷ count`.
5. **Cell center** (default) aims at the middle of the cell. **Top-left** aims at the cell’s top-left corner. A miss of about half a cell is usually this setting.
6. If you already know the cell size in pixels, fill width and height and click **Rebuild region from cell size**. The box grows from its top-left by `width × columns` and `height × rows`.

Runtime mapping:

```text
screen x = image x × (target width / image width)
screen y = image y × (target height / image height)
```

Each layout stores its own target size. If the game window is not at the screen origin, capture the whole screen rather than the window alone, or the cursor will be offset.

### Layouts

Split bag, stash, and shop into separate layouts. Resolution and color probes belong to that layout.

- **Add layout** / **Copy** / **Delete**. One layout must remain. Copy keeps regions and probes; the switch key starts empty.
- Click a row to select it. Right-click → **Rename layout**.
- The key chip on the row is the dedicated “switch to this layout” key. Click it, then press a key. `Esc` or right-click cancels. `Backspace` / `Delete` clears it.
- Bottom-bar **Previous layout** / **Next layout** cycle the list.

### Cross-region links

One layout can hold several grids (main bag, hotbar, a side panel).

1. Right-click a region → **Link region…** and pick another. You need at least two regions.
2. The axis comes from the two **centers**: the larger of horizontal and vertical distance becomes left/right or up/down, and the link is written both ways. An existing link on that side is replaced.
3. Creating a link turns **Cross-region move** on.
4. The region list shows marks such as `←1` `→2`. The number is the other region’s 1-based index.
5. **Clear links** drops this region’s four sides and the reverse links that pointed back at it.

At the edge of a region:

| Cross-region move | Link on that side | Result |
|-------------------|-------------------|--------|
| On | Yes | Enter the neighbor, on the same row or column, at the edge cell |
| On | No | Stay on the edge. No wrap |
| Off | — | Wrap inside this region only |

### Color probes

Probes answer “which layout is on screen?” and switch automatically. Sampling starts with the process; you do not have to activate mouse mode first.

1. Load a screenshot that matches the live UI.
2. Click **色** on that layout’s row (the button turns green once probes exist).
3. **Start picking**, then click stable pixels on the canvas: a title bar, a fixed icon, a background that does not change with the item. `Esc` or the button again stops picking.
4. Tolerance defaults to ±15. 12–18 is the range the dialog suggests. **Save & enable** writes the current tolerance onto every probe of this layout and saves immediately.
5. Right-click **色** to clear the probes and turn detection off for that layout.

Each probe stores image `(x, y)` and RGB. About every 0.4s the app maps those points through the layout’s resolution and samples the screen (`GetPixel`). **All** probes must fall inside tolerance. If several layouts match, the current one stays. After a real switch there is about a 1 second cooldown. An empty `feature_points` list means off.

### Mouse glide

1. Click a bottom-bar chip, then press the key. `Esc` / right-click cancels. `Backspace` / `Delete` clears. Shift, Ctrl, and Alt alone are ignored.
2. **Activate** starts unbound. Arrows move one cell. `PageUp` / `PageDown` select the previous / next region.
3. Click **Activate**, or press its hotkey.
   - Activation turns **global lock** on so the boxes are not dragged by accident. Turning activation off does not clear the lock; uncheck **Global lock** on the left before editing.
   - If **Draw layout borders** is checked, the full-screen overlay appears, and it hides again when you deactivate.
4. Cell hotkeys move the cursor only while activated. Holding a key repeats.
5. Motion is a series of relative `SendInput` moves (about 8 steps when close, about 26 when far), then `SetCursorPos`. While mouse mode is on, process priority is raised and restored on deactivate.

## Configuration

One file per profile: `configs/<name>.json`. The active profile is stored in `active_config.json` (`{ "active": "2" }`), and UI language is stored in `ui_lang.json` (`{ "lang": "zh" }` or `{ "lang": "en" }`). Legacy `layouts.json` / `hotkeys.json` in the app directory are migrated automatically when `configs/` has no JSON files yet. All fields remain 100% compatible with previous versions.

## Build & Test

```bash
# Run desktop GUI (release optimized)
cargo run --release

# Build release EXE + C ABI DLL
cargo build --release

# Run full test suite (models, configs, SDK, C ABI FFI, JSON-RPC)
cargo test

# Verify zero-GUI headless SDK build & tests
cargo test --no-default-features
```

GitHub Actions ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) automatically runs all tests, compiles both `Controller-Bagbuddy.exe` and `controller_bagbuddy.dll` + `include/bagbuddy.h` on `windows-latest`, uploads artifacts on every push/PR/manual dispatch, and packages a release zip on `v*` tags.

## Repository layout

| Path | Role |
|------|------|
| `Cargo.toml` / `build.rs` / `app.manifest` | Crate manifest, size-optimized release profile, Windows icon & manifest |
| `src/main.rs` / `src/lib.rs` | Binary entry point (CLI + GUI) and library root re-exports |
| `src/api.rs` / `src/ffi.rs` / `src/cli.rs` | Headless Rust SDK, C ABI DLL exports, and CLI / JSON-RPC bridge |
| `src/model.rs` / `src/config.rs` / `src/keys.rs` / `src/i18n.rs` | Grid math, profile storage, key normalization, and bilingual i18n |
| `src/platform/` / `src/overlay.rs` / `src/workers.rs` | Win32 cursor/pixel ops, click-through overlay, and background workers |
| `src/app.rs` / `src/ui/` | Optional `egui`/`eframe` desktop editor (`gui` feature) |
| `include/bagbuddy.h` | C / C++ header for `controller_bagbuddy.dll` |
| `tests/core_tests.rs` | Integration tests for core, SDK, C ABI FFI, and JSON-RPC |
| `.github/workflows/ci.yml` | GitHub Actions CI & tag release workflow |
| `configs/` / `active_config.json` | Sample profiles and active profile pointer |

## FAQ

**The window flashes and disappears after I cancel UAC.**  
Global hotkeys need an administrator. Start again and accept UAC, or pass `--no-admin` for CLI / headless usage.

**Hotkeys do nothing.**  
Use the elevated process. If a chip is stuck on “press a key…”, press `Esc`. Modifier keys alone cannot be bound. If the game already uses that key, bind another one, such as a numpad key or `F10`.

**Activate is on, but the cursor does not move, or it leaves the screen.**  
Check that the region’s columns and rows are not zero, and compare target resolution with the screenshot. A miss of about half a cell is the origin: switch between **Cell center** and **Top-left**.

**How do I glue this into Python / C# / Electron / C++?**  
Spawn `Controller-Bagbuddy.exe --json-rpc --no-admin` for simple line-delimited JSON IPC, or load `controller_bagbuddy.dll` directly using `include/bagbuddy.h`.

## License

There is no LICENSE file and no chosen open-source license. The source is published here as a local tool. Decide for yourself before you reuse or redistribute it, and follow the game’s terms if you point it at one.

</details>
