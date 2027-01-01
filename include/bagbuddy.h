/* 头文件防重保护宏起始。 */
#ifndef BAGBUDDY_H
#define BAGBUDDY_H

/* 引入标准尺寸类型 size_t。 */
#include <stddef.h>
/* 引入定宽整型 uint8_t、uint32_t、int32_t。 */
#include <stdint.h>

/* 在 Windows 平台上根据静态/动态链接场景定义 DLL 导入导出修饰符。 */
#if defined(_WIN32) || defined(__CYGWIN__)
  /* 若定义了静态链接宏则无需 dllimport/dllexport。 */
  #if defined(BAGBUDDY_STATIC)
    #define BAGBUDDY_API
  /* 构建库本身时导出符号。 */
  #elif defined(BAGBUDDY_EXPORTS)
    #define BAGBUDDY_API __declspec(dllexport)
  /* 外部程序链接 controller_bagbuddy.dll 时导入符号。 */
  #else
    #define BAGBUDDY_API __declspec(dllimport)
  #endif
/* 非 Windows 平台默认为空修饰符。 */
#else
  #define BAGBUDDY_API
#endif

/* 在 C++ 编译环境下按 C ABI 链接，防止符号名修饰。 */
#ifdef __cplusplus
extern "C" {
#endif

/* 步进状态码：句柄为空或当前大区无任何格子。 */
#define BAGBUDDY_STEP_EMPTY           0
/* 步进状态码：在当前大区内成功移动到目标格子。 */
#define BAGBUDDY_STEP_MOVED           1
/* 步进状态码：通过跨区链接成功跳转到相邻大区。 */
#define BAGBUDDY_STEP_SWITCHED_REGION 2
/* 步进状态码：跨区模式下到达边缘且无该方向链接而被阻挡。 */
#define BAGBUDDY_STEP_BLOCKED         3

/* 不透明的 Bagbuddy 引擎实例句柄前置声明。 */
typedef struct BagbuddyHandle BagbuddyHandle;

/* C ABI 兼容的屏幕坐标结构体。 */
typedef struct BagbuddyPoint {
    /* 坐标是否有效（1 为有效，0 为无效或空句柄）。 */
    uint8_t valid;
    /* 映射后的屏幕 X 坐标（像素）。 */
    int32_t x;
    /* 映射后的屏幕 Y 坐标（像素）。 */
    int32_t y;
} BagbuddyPoint;

/* C ABI 兼容的格子步进结果结构体。 */
typedef struct BagbuddyStepResult {
    /* 步进结果状态码（对应 BAGBUDDY_STEP_* 宏）。 */
    int32_t status;
    /* 步进后的当前大区索引。 */
    size_t region_idx;
    /* 步进后的当前格子线性索引。 */
    size_t cell_index;
    /* 步进后当前格子映射的屏幕 X 坐标。 */
    int32_t screen_x;
    /* 步进后当前格子映射的屏幕 Y 坐标。 */
    int32_t screen_y;
} BagbuddyStepResult;

/* 从指定配置目录创建引擎句柄（app_dir 为 NULL 或空串时使用默认目录）。 */
BAGBUDDY_API BagbuddyHandle *bagbuddy_create(const char *app_dir);

/* 从内存 UTF-8 JSON 字符串创建引擎句柄（解析失败或空指针返回 NULL）。 */
BAGBUDDY_API BagbuddyHandle *bagbuddy_create_from_json(const char *json);

/* 销毁引擎句柄并释放全部资源（传入 NULL 安全无操作）。 */
BAGBUDDY_API void bagbuddy_destroy(BagbuddyHandle *handle);

/* 按名称加载 configs/<name>.json 配置文件（成功返回 1，失败返回 0）。 */
BAGBUDDY_API int32_t bagbuddy_load_profile(BagbuddyHandle *handle, const char *name);

/* 将当前配置保存回磁盘（成功返回 1，失败返回 0）。 */
BAGBUDDY_API int32_t bagbuddy_save_profile(BagbuddyHandle *handle);

/* 导出当前配置为堆分配的 NUL 结尾 JSON 字符串（须调用 bagbuddy_free_string 释放）。 */
BAGBUDDY_API char *bagbuddy_export_json(const BagbuddyHandle *handle);

/* 释放由 bagbuddy_export_json 返回的字符串内存（传入 NULL 安全无操作）。 */
BAGBUDDY_API void bagbuddy_free_string(char *ptr);

/* 获取当前配置包含的背包界面总数（句柄为空时返回 0）。 */
BAGBUDDY_API size_t bagbuddy_layout_count(const BagbuddyHandle *handle);

/* 获取当前选中的背包界面索引（句柄为空时返回 0）。 */
BAGBUDDY_API size_t bagbuddy_current_layout(const BagbuddyHandle *handle);

/* 切换到指定索引的背包界面（成功返回 1，越界或空句柄返回 0）。 */
BAGBUDDY_API int32_t bagbuddy_switch_layout(BagbuddyHandle *handle, size_t idx);

/* 获取当前背包界面下的大区总数（句柄为空时返回 0）。 */
BAGBUDDY_API size_t bagbuddy_region_count(const BagbuddyHandle *handle);

/* 获取当前选中的大区索引（句柄为空时返回 0）。 */
BAGBUDDY_API size_t bagbuddy_current_region(const BagbuddyHandle *handle);

/* 选中当前界面下的指定大区（成功返回 1，越界或空句柄返回 0）。 */
BAGBUDDY_API int32_t bagbuddy_select_region(BagbuddyHandle *handle, size_t idx);

/* 设置参考截图尺寸（width 或 height 为 0 时清除截图尺寸恢复 1:1 映射）。 */
BAGBUDDY_API void bagbuddy_set_image_size(BagbuddyHandle *handle, uint32_t width, uint32_t height);

/* 开启或关闭跨区域移动（enabled 非 0 开启，0 关闭）。 */
BAGBUDDY_API void bagbuddy_set_cross_region(BagbuddyHandle *handle, uint8_t enabled);

/* 开启或关闭移鼠激活模式（enabled 非 0 开启，0 关闭）。 */
BAGBUDDY_API void bagbuddy_set_mouse_active(BagbuddyHandle *handle, uint8_t enabled);

/* 开启或关闭屏幕置顶穿透辅助线（enabled 非 0 开启，0 关闭）。 */
BAGBUDDY_API void bagbuddy_set_overlay(BagbuddyHandle *handle, uint8_t enabled);

/* 按 (dcol, drow) 步进格子，返回步进状态、目标大区/格子索引与屏幕坐标。 */
BAGBUDDY_API BagbuddyStepResult bagbuddy_step(BagbuddyHandle *handle, int32_t dcol, int32_t drow);

/* 将系统光标平滑移动到当前选中格子并返回目标屏幕坐标。 */
BAGBUDDY_API BagbuddyPoint bagbuddy_move_to_current(BagbuddyHandle *handle);

/* 查询当前选中格子的映射屏幕坐标（纯计算，不移动真实光标）。 */
BAGBUDDY_API BagbuddyPoint bagbuddy_get_current_point(const BagbuddyHandle *handle);

/* 执行一次屏幕特征点自动匹配（命中返回 >=0 的界面索引，未命中返回 -1）。 */
BAGBUDDY_API int32_t bagbuddy_detect_layout(BagbuddyHandle *handle);

/* 返回静态版本号字符串指针（例如 "2.0.0"，调用方切勿释放）。 */
BAGBUDDY_API const char *bagbuddy_version(void);

/* 结束 C++ extern "C" 区块。 */
#ifdef __cplusplus
}
#endif

/* 结束头文件防重保护宏。 */
#endif /* BAGBUDDY_H */
