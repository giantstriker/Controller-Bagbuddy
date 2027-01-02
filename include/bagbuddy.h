/* Controller Bagbuddy C ABI header. */
#ifndef BAGBUDDY_H
#define BAGBUDDY_H

#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32) || defined(__CYGWIN__)
  #if defined(BAGBUDDY_STATIC)
    #define BAGBUDDY_API
  #elif defined(BAGBUDDY_EXPORTS)
    #define BAGBUDDY_API __declspec(dllexport)
  #else
    #define BAGBUDDY_API __declspec(dllimport)
  #endif
#else
  #define BAGBUDDY_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define BAGBUDDY_STEP_EMPTY           0
#define BAGBUDDY_STEP_MOVED           1
#define BAGBUDDY_STEP_SWITCHED_REGION 2
#define BAGBUDDY_STEP_BLOCKED         3

#define BAGBUDDY_TRAJECTORY_LINEAR_FAST   0
#define BAGBUDDY_TRAJECTORY_HUMAN_FAST    1
#define BAGBUDDY_TRAJECTORY_HUMAN_NATURAL 2

typedef struct BagbuddyHandle BagbuddyHandle;

typedef struct BagbuddyPoint {
    uint8_t valid;
    int32_t x;
    int32_t y;
} BagbuddyPoint;

typedef struct BagbuddyStepResult {
    int32_t status;
    size_t region_idx;
    size_t cell_index;
    int32_t screen_x;
    int32_t screen_y;
} BagbuddyStepResult;

/* Create an engine handle from `app_dir_utf8` (NULL or empty uses runtime default). */
BAGBUDDY_API BagbuddyHandle *bagbuddy_create(const char *app_dir_utf8);

/* Create an in-memory engine handle from UTF-8 JSON (returns NULL on error). */
BAGBUDDY_API BagbuddyHandle *bagbuddy_create_from_json(const char *profile_json_utf8);

/* Destroy an engine handle and release all resources (NULL-safe). */
BAGBUDDY_API void bagbuddy_destroy(BagbuddyHandle *handle);

/* Load `configs/<profile_name_utf8>.json` (returns 1 on success, 0 on failure). */
BAGBUDDY_API int32_t bagbuddy_load_profile(BagbuddyHandle *handle, const char *profile_name_utf8);

/* Save the active profile to disk (returns 1 on success, 0 on failure). */
BAGBUDDY_API int32_t bagbuddy_save_profile(BagbuddyHandle *handle);

/* Export the active profile as a heap-allocated JSON string; free via bagbuddy_free_string(). */
BAGBUDDY_API char *bagbuddy_export_json(const BagbuddyHandle *handle);

/* Free a string returned by bagbuddy_export_json() (NULL-safe). */
BAGBUDDY_API void bagbuddy_free_string(char *utf8_string);

BAGBUDDY_API size_t bagbuddy_layout_count(const BagbuddyHandle *handle);
BAGBUDDY_API size_t bagbuddy_current_layout(const BagbuddyHandle *handle);
BAGBUDDY_API int32_t bagbuddy_switch_layout(BagbuddyHandle *handle, size_t layout_index);

BAGBUDDY_API size_t bagbuddy_region_count(const BagbuddyHandle *handle);
BAGBUDDY_API size_t bagbuddy_current_region(const BagbuddyHandle *handle);
BAGBUDDY_API int32_t bagbuddy_select_region(BagbuddyHandle *handle, size_t region_index);

/* Set reference screenshot size (0 in either axis clears it back to 1:1 mapping). */
BAGBUDDY_API void bagbuddy_set_image_size(BagbuddyHandle *handle, uint32_t image_width, uint32_t image_height);

BAGBUDDY_API void bagbuddy_set_cross_region(BagbuddyHandle *handle, uint8_t enabled);
BAGBUDDY_API void bagbuddy_set_mouse_active(BagbuddyHandle *handle, uint8_t enabled);
BAGBUDDY_API void bagbuddy_set_overlay(BagbuddyHandle *handle, uint8_t enabled);

/* Configure mouse trajectory mode & landing jitter (setters return 1 on success, 0 on error; getters return -1 on NULL). */
BAGBUDDY_API int32_t bagbuddy_set_trajectory_mode(BagbuddyHandle *handle, int32_t trajectory_mode);
BAGBUDDY_API int32_t bagbuddy_get_trajectory_mode(const BagbuddyHandle *handle);
BAGBUDDY_API int32_t bagbuddy_set_landing_jitter(BagbuddyHandle *handle, uint8_t jitter_radius_px);
BAGBUDDY_API int32_t bagbuddy_get_landing_jitter(const BagbuddyHandle *handle);
BAGBUDDY_API int32_t bagbuddy_set_motion_params(
    BagbuddyHandle *handle,
    int32_t trajectory_mode,
    uint8_t jitter_radius_px,
    double duration_scale,
    double arc_intensity
);

/* Step by (delta_col, delta_row) and return status, new indices, and mapped screen coordinates. */
BAGBUDDY_API BagbuddyStepResult bagbuddy_step(BagbuddyHandle *handle, int32_t delta_col, int32_t delta_row);

/* Smoothly move the OS cursor to the current cell and return its screen point. */
BAGBUDDY_API BagbuddyPoint bagbuddy_move_to_current(BagbuddyHandle *handle);

/* Compute the current cell's mapped screen point without moving the cursor. */
BAGBUDDY_API BagbuddyPoint bagbuddy_get_current_point(const BagbuddyHandle *handle);

/* Run one screen feature-point match pass (returns matched layout index >= 0, or -1). */
BAGBUDDY_API int32_t bagbuddy_detect_layout(BagbuddyHandle *handle);

/* Return a static NUL-terminated version string (do not free). */
BAGBUDDY_API const char *bagbuddy_version(void);

#ifdef __cplusplus
}
#endif

#endif /* BAGBUDDY_H */
