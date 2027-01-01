/* Weak fallback symbols for libdrm functions referenced by WPE WebKit, GStreamer, Mesa EGL/Gallium and FFmpeg
 * that meo-vulkan's replacement libdrm.so.2 does not yet export (filed as a MeoOS NEED).
 *
 * Preloaded AFTER /data/apps/meo-vulkan/lib/libdrm.so.2 in LD_PRELOAD, so any symbol that meo-vulkan
 * provides (such as ANV's drmPrimeHandleToFD or future additions) always wins. */
#include <errno.h>
#include <stddef.h>
#include <stdlib.h>

#define WEAK_ERR(name) \
    __attribute__((weak)) int name(void) { errno = ENOSYS; return -1; }
#define WEAK_NULL(name) \
    __attribute__((weak)) void *name(void) { errno = ENOSYS; return NULL; }

__attribute__((weak)) int drmDevicesEqual(const void *a, const void *b)
{
    return a == b;
}

__attribute__((weak)) int drmGetNodeTypeFromFd(int fd)
{
    (void)fd;
    return 2; /* DRM_NODE_RENDER */
}

/* FFmpeg's libavutil and libva-x11 need the next two and drmGetDeviceNameFromFd: without them the H.264 and AAC
 * plugin does not load. libdrm returns a negative errno here. */
__attribute__((weak)) int drmGetDevice(int fd, void **device)
{
    (void)fd;
    if (device) *device = NULL;
    return -ENOSYS;
}

__attribute__((weak)) void drmFree(void *p)
{
    free(p);
}

WEAK_ERR(drmCommandWriteRead)
WEAK_ERR(drmError)
WEAK_ERR(drmGetMagic)
WEAK_ERR(drmModeAddFB)
WEAK_ERR(drmModePageFlip)
WEAK_ERR(drmModeSetCrtc)
WEAK_ERR(drmPrimeHandleToFD)
WEAK_ERR(drmWaitVBlank)

WEAK_NULL(drmGetDeviceNameFromFd)
WEAK_NULL(drmGetDeviceNameFromFd2)
WEAK_NULL(drmGetFormatModifierName)
WEAK_NULL(drmGetFormatModifierVendor)
WEAK_NULL(drmGetPrimaryDeviceNameFromFd)
WEAK_NULL(drmGetRenderDeviceNameFromFd)
