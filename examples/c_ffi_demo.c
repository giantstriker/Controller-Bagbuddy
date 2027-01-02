/*
 * Minimal C ABI integration example for controller_bagbuddy.dll + include/bagbuddy.h.
 *
 * Build with MSVC (from repo root or extracted SDK package):
 *   cl /Iinclude examples\c_ffi_demo.c controller_bagbuddy.dll.lib
 *
 * Build with MinGW-w64 gcc:
 *   gcc -Iinclude examples/c_ffi_demo.c -L. -lcontroller_bagbuddy -o c_ffi_demo.exe
 */

#include "bagbuddy.h"

#include <stdio.h>
#include <stdlib.h>

static const char *SAMPLE_PROFILE_JSON =
    "{"
    "  \"layouts\": [{"
    "    \"name\": \"Bag\","
    "    \"switch_key\": \"d\","
    "    \"res_w\": \"1920\","
    "    \"res_h\": \"1080\","
    "    \"feature_points\": [],"
    "    \"regions\": ["
    "      {"
    "        \"name\": \"LeftBag\","
    "        \"rx1\": 0, \"ry1\": 0, \"rx2\": 100, \"ry2\": 100,"
    "        \"cols\": 2, \"rows\": 2, \"cell_w\": \"50\", \"cell_h\": \"50\","
    "        \"origin\": \"center\", \"locked\": false,"
    "        \"link_left\": null, \"link_right\": 1, \"link_up\": null, \"link_down\": null"
    "      },"
    "      {"
    "        \"name\": \"RightBag\","
    "        \"rx1\": 200, \"ry1\": 0, \"rx2\": 300, \"ry2\": 100,"
    "        \"cols\": 2, \"rows\": 2, \"cell_w\": \"50\", \"cell_h\": \"50\","
    "        \"origin\": \"center\", \"locked\": false,"
    "        \"link_left\": 0, \"link_right\": null, \"link_up\": null, \"link_down\": null"
    "      }"
    "    ]"
    "  }],"
    "  \"hotkeys\": {},"
    "  \"cross_region\": true"
    "}";

int main(void) {
    printf("Controller Bagbuddy C SDK v%s\n", bagbuddy_version());

    BagbuddyHandle *handle = bagbuddy_create_from_json(SAMPLE_PROFILE_JSON);
    if (!handle) {
        fprintf(stderr, "Failed to initialize BagbuddyHandle from JSON\n");
        return EXIT_FAILURE;
    }

    bagbuddy_set_image_size(handle, 1920, 1080);
    bagbuddy_set_cross_region(handle, 1);

    BagbuddyPoint start = bagbuddy_get_current_point(handle);
    printf("Start point: valid=%u (%d, %d) [layouts=%zu, regions=%zu]\n",
           start.valid,
           start.x,
           start.y,
           bagbuddy_layout_count(handle),
           bagbuddy_region_count(handle));

    /* Step right within LeftBag (cell 0 -> cell 1) */
    BagbuddyStepResult s1 = bagbuddy_step(handle, 1, 0);
    printf("Step 1 right: status=%d region=%zu cell=%zu screen=(%d, %d)\n",
           s1.status, s1.region_idx, s1.cell_index, s1.screen_x, s1.screen_y);

    /* Step right again to cross the bidirectional link into RightBag */
    BagbuddyStepResult s2 = bagbuddy_step(handle, 1, 0);
    printf("Step 2 right: status=%d region=%zu cell=%zu screen=(%d, %d)\n",
           s2.status, s2.region_idx, s2.cell_index, s2.screen_x, s2.screen_y);

    char *exported = bagbuddy_export_json(handle);
    if (exported) {
        printf("Exported JSON:\n%s\n", exported);
        bagbuddy_free_string(exported);
    }

    bagbuddy_destroy(handle);
    return EXIT_SUCCESS;
}
