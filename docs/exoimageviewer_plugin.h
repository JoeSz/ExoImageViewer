/* Interface of the plugins of ExoImageViewer that are loaded as a library (docs/plugins.md).
   All sizes are bytes or pixels; all texts are UTF-8 with a 0 at the end. */
#ifndef EXOIMAGEVIEWER_PLUGIN_H
#define EXOIMAGEVIEWER_PLUGIN_H

#include <stdint.h>

#ifdef _WIN32
#define EXO_EXPORT __declspec(dllexport)
#else
#define EXO_EXPORT __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* The picture, or its selected part. Only to read, and only until exoimageviewer_plugin_run returns. */
typedef struct {
    uint32_t size;          /* of this structure: later versions add fields at the end */
    uint32_t width;         /* 0 for an action with input = "path" */
    uint32_t height;
    uint32_t channels;      /* 3: red green blue, 4: red green blue alpha; one byte each */
    uint64_t stride;        /* from one row to the next: may be more than width * channels */
    const uint8_t *pixels;
    const char *path;       /* of the file; "" if the picture is not saved yet */
} ExoImage;

/* What the viewer offers. `context` is the first parameter of every function. */
typedef struct {
    uint32_t size;
    void *context;
    /* Room for the result, rows of width * channels bytes. NULL: not enough memory; then return 1. */
    uint8_t *(*new_image)(void *context, uint32_t width, uint32_t height, uint32_t channels);
    /* A result that is a text. */
    void (*set_text)(void *context, const char *text);
    /* From 0 to 1. Returns 1 when the user wants to stop: then return soon. */
    int32_t (*progress)(void *context, float part);
    /* Why it did not work; then return 1. */
    void (*fail)(void *context, const char *reason);
} ExoHost;

/* The two functions of the plugin. */
EXO_EXPORT uint32_t exoimageviewer_plugin_api(void); /* returns 1 */
EXO_EXPORT int32_t exoimageviewer_plugin_run(const char *action, const ExoImage *image, const ExoHost *host); /* 0: it worked */

#ifdef __cplusplus
}
#endif
#endif
