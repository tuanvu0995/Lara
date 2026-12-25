/* Step 4 (the ladder's egl.c): an EGL context with no window system (Mesa's surfaceless platform), one clear and one pixel
 * read back. */
#define _GNU_SOURCE
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES2/gl2.h>
#include "common.h"

#define CHECK(ok, what) do { if (!(ok)) { printf("egl: %s failed, EGL error %#x\n", what, eglGetError()); return 1; } } while (0)

int main(void)
{
    set_environment();
    puts("egl: start");
    EGLDisplay display = eglGetPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA, EGL_DEFAULT_DISPLAY, NULL);
    CHECK(display != EGL_NO_DISPLAY, "eglGetPlatformDisplay");
    CHECK(eglInitialize(display, NULL, NULL), "eglInitialize");
    CHECK(eglBindAPI(EGL_OPENGL_ES_API), "eglBindAPI");
    const EGLint attributes[] = { EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE };
    EGLContext context = eglCreateContext(display, EGL_NO_CONFIG_KHR, EGL_NO_CONTEXT, attributes);
    CHECK(context != EGL_NO_CONTEXT, "eglCreateContext");
    CHECK(eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, context), "eglMakeCurrent");

    GLuint buffer, target;
    glGenRenderbuffers(1, &buffer);
    glBindRenderbuffer(GL_RENDERBUFFER, buffer);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB565, 16, 16);
    glGenFramebuffers(1, &target);
    glBindFramebuffer(GL_FRAMEBUFFER, target);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, buffer);
    glClearColor(0, 1, 0, 1);
    glClear(GL_COLOR_BUFFER_BIT);
    unsigned char pixel[4] = { 0 };
    glReadPixels(8, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
    printf("egl: %s, pixel %d,%d,%d\n", (const char *)glGetString(GL_RENDERER), pixel[0], pixel[1], pixel[2]);
    CHECK(pixel[1] == 255 && !pixel[0] && !pixel[2], "the pixel");
    puts("egl: ok");
    return 0;
}
