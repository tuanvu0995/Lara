/* Step 1 of GPU rendering (docs/browser.md): EGL surfaceless + GLES2 on Mesa Zink (Vulkan/Venus) against
 * softpipe. Draws a triangle into an FBO, checks the read-back pixels and reports 1920x1080 frame times with
 * and without full-frame CPU readback.
 *
 *   s4-zink [--zink | --softpipe] [--size WxH] [--frames N] [--warmup N]
 */
#define _GNU_SOURCE
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES2/gl2.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

/* MeoOS manifest (docs/sandbox-design.md): asks for the GPU (bit 20). */
__attribute__((section(".note.c3os"), used, aligned(4)))
static const struct {
    uint32_t namesz, descsz, type;
    char name[8];
    uint16_t version, size;
    uint32_t request, flags, zero;
} note = { 5, 16, 1, "c3os", 1, 16, 1u << 20 /* SBX_GPU */, 0, 0 };

#define CHECK_EGL(ok, what) do { \
    if (!(ok)) { \
        fprintf(stderr, "s4-zink FAIL: %s (EGL error %#x)\n", what, eglGetError()); \
        return 1; \
    } \
} while (0)

#define CHECK_GL(what) do { \
    GLenum err_ = glGetError(); \
    if (err_ != GL_NO_ERROR) { \
        fprintf(stderr, "s4-zink FAIL: %s (GL error %#x)\n", what, err_); \
        return 1; \
    } \
} while (0)

/* Temporary symbol bridge for Mesa libEGL_mesa.so.0 when running against meo-vulkan's unmodified libdrm.so.2
 * (which does not export drmDevicesEqual yet; filed as NEED for MeoOS tools/venus/libdrm.c). */
int drmDevicesEqual(const void *a, const void *b) { return a == b; }

static double now_ms(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec * 1e3 + (double)t.tv_nsec * 1e-6;
}

static int cmp_double(const void *a, const void *b)
{
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

static GLuint compile_shader(GLenum type, const char *src)
{
    GLuint s = glCreateShader(type);
    glShaderSource(s, 1, &src, NULL);
    glCompileShader(s);
    GLint ok = 0;
    glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
    if (!ok) {
        char log[512];
        glGetShaderInfoLog(s, sizeof log, NULL, log);
        fprintf(stderr, "s4-zink FAIL: shader compile: %s\n", log);
        return 0;
    }
    return s;
}

static void report_times(const char *label, double *ms, int n)
{
    double sum = 0;
    for (int i = 0; i < n; i++) sum += ms[i];
    qsort(ms, (size_t)n, sizeof(double), cmp_double);
    double med = (n & 1) ? ms[n / 2] : 0.5 * (ms[n / 2 - 1] + ms[n / 2]);
    double mean = sum / n;
    printf("s4-zink: %-18s n=%d median=%.2f ms (%.1f fps) mean=%.2f ms min=%.2f ms max=%.2f ms\n",
           label, n, med, med > 0 ? 1000.0 / med : 0.0, mean, ms[0], ms[n - 1]);
}

static int is_red(const uint8_t *p)  { return p[0] >= 250 && p[1] <= 4 && p[2] <= 4; }
static int is_blue(const uint8_t *p) { return p[0] <= 4 && p[1] <= 4 && p[2] >= 250; }

int main(int argc, char **argv)
{
    int use_zink = 1;
    int use_sw_device = 0;
    int width = 1920, height = 1080;
    int frames = -1, warmup = 3;

    for (int i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "--zink")) use_zink = 1;
        else if (!strcmp(argv[i], "--softpipe")) use_zink = 0;
        else if (!strcmp(argv[i], "--sw-device")) use_sw_device = 1;
        else if (!strcmp(argv[i], "--size") && i + 1 < argc) {
            if (sscanf(argv[++i], "%dx%d", &width, &height) != 2 || width < 16 || height < 16) {
                fprintf(stderr, "s4-zink: bad --size\n");
                return 2;
            }
        } else if (!strcmp(argv[i], "--frames") && i + 1 < argc) {
            frames = atoi(argv[++i]);
        } else if (!strcmp(argv[i], "--warmup") && i + 1 < argc) {
            warmup = atoi(argv[++i]);
        } else {
            fprintf(stderr, "usage: s4-zink [--zink | --softpipe] [--size WxH] [--frames N] [--warmup N]\n");
            return 2;
        }
    }
    if (frames < 1) frames = use_zink ? 30 : 10;
    if (warmup < 0) warmup = 0;

    setvbuf(stdout, NULL, _IOLBF, 0);
    setvbuf(stderr, NULL, _IOLBF, 0);

    if (use_zink) {
        unsetenv("GALLIUM_DRIVER");
        setenv("MESA_LOADER_DRIVER_OVERRIDE", "zink", 1);
        /* Point Khronos Vulkan loader at meo-vulkan's Venus ICD if installed and not overridden. */
        const char *icd = "/data/apps/meo-vulkan/share/vulkan/icd.d/virtio_icd.json";
        if (!access(icd, R_OK)) setenv("VK_DRIVER_FILES", icd, 0);
    } else {
        unsetenv("MESA_LOADER_DRIVER_OVERRIDE");
        setenv("GALLIUM_DRIVER", "softpipe", 1);
    }
    if (!access("/data/apps/s4-zink/share/glvnd/egl_vendor.d", R_OK)) {
        setenv("__EGL_VENDOR_LIBRARY_DIRS", "/data/apps/s4-zink/share/glvnd/egl_vendor.d", 0);
        setenv("GBM_BACKENDS_PATH", "/data/apps/s4-zink/lib/gbm", 0);
    }

    printf("s4-zink: mode=%s size=%dx%d warmup=%d frames=%d\n",
           use_zink ? "zink" : "softpipe", width, height, warmup, frames);

    double t0 = now_ms();
    EGLDisplay display = EGL_NO_DISPLAY;
    if (use_sw_device) {
        PFNEGLQUERYDEVICESEXTPROC query_devices =
            (PFNEGLQUERYDEVICESEXTPROC)eglGetProcAddress("eglQueryDevicesEXT");
        PFNEGLQUERYDEVICESTRINGEXTPROC query_dev_str =
            (PFNEGLQUERYDEVICESTRINGEXTPROC)eglGetProcAddress("eglQueryDeviceStringEXT");
        EGLDeviceEXT devs[8];
        EGLint ndev = 0;
        if (query_devices && query_devices(8, devs, &ndev)) {
            for (EGLint i = 0; i < ndev; i++) {
                const char *exts = query_dev_str ? query_dev_str(devs[i], EGL_EXTENSIONS) : "";
                printf("s4-zink: EGLDevice[%d]: %s\n", i, exts ? exts : "(none)");
                if (exts && strstr(exts, "EGL_MESA_device_software")) {
                    display = eglGetPlatformDisplay(EGL_PLATFORM_DEVICE_EXT, devs[i], NULL);
                }
            }
        }
        CHECK_EGL(display != EGL_NO_DISPLAY, "eglGetPlatformDisplay(DEVICE_EXT sw)");
    } else {
        display = eglGetPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA, EGL_DEFAULT_DISPLAY, NULL);
        CHECK_EGL(display != EGL_NO_DISPLAY, "eglGetPlatformDisplay(SURFACELESS)");
    }
    EGLint major = 0, minor = 0;
    CHECK_EGL(eglInitialize(display, &major, &minor), "eglInitialize");
    CHECK_EGL(eglBindAPI(EGL_OPENGL_ES_API), "eglBindAPI");

    const EGLint ctx_attr3[] = { EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE };
    const EGLint ctx_attr2[] = { EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE };
    EGLContext ctx = eglCreateContext(display, EGL_NO_CONFIG_KHR, EGL_NO_CONTEXT, ctx_attr3);
    if (ctx == EGL_NO_CONTEXT)
        ctx = eglCreateContext(display, EGL_NO_CONFIG_KHR, EGL_NO_CONTEXT, ctx_attr2);
    CHECK_EGL(ctx != EGL_NO_CONTEXT, "eglCreateContext");
    CHECK_EGL(eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, ctx), "eglMakeCurrent");
    double init_ms = now_ms() - t0;

    const char *vendor = (const char *)glGetString(GL_VENDOR);
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    const char *version = (const char *)glGetString(GL_VERSION);
    printf("s4-zink: EGL %d.%d init=%.1f ms\n", major, minor, init_ms);
    printf("s4-zink: GL_VENDOR   = %s\n", vendor ? vendor : "(null)");
    printf("s4-zink: GL_RENDERER = %s\n", renderer ? renderer : "(null)");
    printf("s4-zink: GL_VERSION  = %s\n", version ? version : "(null)");

    if (use_zink) {
        if (!renderer || !strstr(renderer, "zink") || !strstr(renderer, "Venus")) {
            fprintf(stderr, "s4-zink FAIL: GL_RENDERER does not name zink and Venus\n");
            return 1;
        }
    }

    /* Color texture + FBO */
    GLuint tex = 0, fbo = 0;
    glGenTextures(1, &tex);
    glBindTexture(GL_TEXTURE_2D, tex);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, width, height, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
    CHECK_GL("glTexImage2D");

    glGenFramebuffers(1, &fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
    GLenum status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
    if (status != GL_FRAMEBUFFER_COMPLETE) {
        fprintf(stderr, "s4-zink FAIL: FBO incomplete (%#x)\n", status);
        return 1;
    }

    static const char *vs_src =
        "attribute vec2 a_pos;\n"
        "void main() { gl_Position = vec4(a_pos, 0.0, 1.0); }\n";
    static const char *fs_src =
        "precision mediump float;\n"
        "uniform vec4 u_color;\n"
        "void main() { gl_FragColor = u_color; }\n";

    GLuint vs = compile_shader(GL_VERTEX_SHADER, vs_src);
    GLuint fs = compile_shader(GL_FRAGMENT_SHADER, fs_src);
    if (!vs || !fs) return 1;
    GLuint prog = glCreateProgram();
    glAttachShader(prog, vs);
    glAttachShader(prog, fs);
    glBindAttribLocation(prog, 0, "a_pos");
    glLinkProgram(prog);
    GLint linked = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &linked);
    if (!linked) {
        char log[512];
        glGetProgramInfoLog(prog, sizeof log, NULL, log);
        fprintf(stderr, "s4-zink FAIL: program link: %s\n", log);
        return 1;
    }
    glUseProgram(prog);
    GLint u_color = glGetUniformLocation(prog, "u_color");

    static const GLfloat tri[6] = { -0.6f, -0.6f,  0.6f, -0.6f,  0.0f, 0.6f };
    GLuint vbo = 0;
    glGenBuffers(1, &vbo);
    glBindBuffer(GL_ARRAY_BUFFER, vbo);
    glBufferData(GL_ARRAY_BUFFER, sizeof tri, tri, GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);
    glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 0, (const void *)0);

    size_t nbytes = (size_t)width * (size_t)height * 4;
    uint8_t *pixels = malloc(nbytes);
    if (!pixels) {
        fprintf(stderr, "s4-zink FAIL: out of memory (%zu bytes)\n", nbytes);
        return 1;
    }

    /* Correctness check: blue background, centered red triangle (area = 18% of NDC). */
    glViewport(0, 0, width, height);
    glClearColor(0.0f, 0.0f, 1.0f, 1.0f);
    glClear(GL_COLOR_BUFFER_BIT);
    glUniform4f(u_color, 1.0f, 0.0f, 0.0f, 1.0f);
    glDrawArrays(GL_TRIANGLES, 0, 3);
    glFinish();
    CHECK_GL("correctness draw");

    memset(pixels, 0, nbytes);
    glReadPixels(0, 0, width, height, GL_RGBA, GL_UNSIGNED_BYTE, pixels);
    CHECK_GL("correctness readback");

    const uint8_t *c00 = pixels + 0;
    const uint8_t *c10 = pixels + ((size_t)(width - 1) * 4);
    const uint8_t *c01 = pixels + ((size_t)(height - 1) * (size_t)width * 4);
    const uint8_t *c11 = pixels + (((size_t)(height - 1) * (size_t)width + (size_t)(width - 1)) * 4);
    const uint8_t *ctr = pixels + (((size_t)(height / 2) * (size_t)width + (size_t)(width / 2)) * 4);

    size_t red_cnt = 0, blue_cnt = 0, total = (size_t)width * (size_t)height;
    for (size_t i = 0; i < total; i++) {
        const uint8_t *p = pixels + i * 4;
        if (is_red(p)) red_cnt++;
        else if (is_blue(p)) blue_cnt++;
    }
    double red_pct = 100.0 * (double)red_cnt / (double)total;
    double blue_pct = 100.0 * (double)blue_cnt / (double)total;
    printf("s4-zink: corners=(%u,%u,%u) (%u,%u,%u) (%u,%u,%u) (%u,%u,%u) center=(%u,%u,%u) red=%.2f%% blue=%.2f%%\n",
           c00[0], c00[1], c00[2], c10[0], c10[1], c10[2],
           c01[0], c01[1], c01[2], c11[0], c11[1], c11[2],
           ctr[0], ctr[1], ctr[2], red_pct, blue_pct);

    if (!is_blue(c00) || !is_blue(c10) || !is_blue(c01) || !is_blue(c11) || !is_red(ctr) ||
        red_pct < 17.0 || red_pct > 19.0 || blue_pct < 80.5 || blue_pct > 83.0) {
        fprintf(stderr, "s4-zink FAIL: triangle pixels do not match expected pattern\n");
        return 1;
    }
    puts("s4-zink: triangle check passed");

    /* Benchmark 1: draw + glFinish (no readback) */
    double *times = malloc((size_t)frames * sizeof(double));
    if (!times) return 1;

    for (int i = -warmup; i < frames; i++) {
        double a = now_ms();
        float g = (float)((i + warmup) & 255) / 255.0f;
        glClearColor(0.0f, g, 1.0f, 1.0f);
        glClear(GL_COLOR_BUFFER_BIT);
        glUniform4f(u_color, 1.0f, g * 0.5f, 0.0f, 1.0f);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
        double dt = now_ms() - a;
        if (i >= 0) times[i] = dt;
    }
    report_times("draw+finish", times, frames);

    /* Benchmark 2: draw + full-frame glReadPixels (what Lara's render_buffer does on full damage) */
    volatile uint32_t sink = 0;
    for (int i = -warmup; i < frames; i++) {
        double a = now_ms();
        float g = (float)((i + warmup) & 255) / 255.0f;
        glClearColor(0.0f, g, 1.0f, 1.0f);
        glClear(GL_COLOR_BUFFER_BIT);
        glUniform4f(u_color, 1.0f, g * 0.5f, 0.0f, 1.0f);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glReadPixels(0, 0, width, height, GL_RGBA, GL_UNSIGNED_BYTE, pixels);
        double dt = now_ms() - a;
        sink += pixels[((size_t)(height / 2) * (size_t)width + (size_t)(width / 2)) * 4];
        if (i >= 0) times[i] = dt;
    }
    (void)sink;
    report_times("draw+readback", times, frames);

    /* Benchmark 3: textured alpha-blended compositing workload (8 fullscreen layers, 256x256 RGBA texture) */
    static const char *cvs_src =
        "attribute vec2 a_pos;\n"
        "attribute vec2 a_uv;\n"
        "varying vec2 v_uv;\n"
        "void main() { v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }\n";
    static const char *cfs_src =
        "precision mediump float;\n"
        "uniform sampler2D u_tex;\n"
        "uniform float u_alpha;\n"
        "varying vec2 v_uv;\n"
        "void main() { vec4 c = texture2D(u_tex, v_uv); gl_FragColor = vec4(c.rgb, u_alpha); }\n";
    GLuint cvs = compile_shader(GL_VERTEX_SHADER, cvs_src);
    GLuint cfs = compile_shader(GL_FRAGMENT_SHADER, cfs_src);
    if (!cvs || !cfs) return 1;
    GLuint cprog = glCreateProgram();
    glAttachShader(cprog, cvs);
    glAttachShader(cprog, cfs);
    glBindAttribLocation(cprog, 0, "a_pos");
    glBindAttribLocation(cprog, 1, "a_uv");
    glLinkProgram(cprog);
    glUseProgram(cprog);
    GLint u_alpha = glGetUniformLocation(cprog, "u_alpha");
    glUniform1i(glGetUniformLocation(cprog, "u_tex"), 0);

    uint8_t *tex_data = malloc(256 * 256 * 4);
    for (int y = 0; y < 256; y++)
        for (int x = 0; x < 256; x++) {
            uint8_t *p = tex_data + (y * 256 + x) * 4;
            p[0] = (uint8_t)x; p[1] = (uint8_t)y; p[2] = (uint8_t)(x ^ y); p[3] = 255;
        }
    GLuint src_tex = 0;
    glGenTextures(1, &src_tex);
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_2D, src_tex);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, 256, 256, 0, GL_RGBA, GL_UNSIGNED_BYTE, tex_data);
    free(tex_data);

    static const GLfloat quad[] = {
        -1.0f, -1.0f, 0.0f, 0.0f,
         1.0f, -1.0f, 1.0f, 0.0f,
        -1.0f,  1.0f, 0.0f, 1.0f,
         1.0f,  1.0f, 1.0f, 1.0f,
    };
    GLuint qvbo = 0;
    glGenBuffers(1, &qvbo);
    glBindBuffer(GL_ARRAY_BUFFER, qvbo);
    glBufferData(GL_ARRAY_BUFFER, sizeof quad, quad, GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);
    glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 4 * sizeof(GLfloat), (const void *)0);
    glEnableVertexAttribArray(1);
    glVertexAttribPointer(1, 2, GL_FLOAT, GL_FALSE, 4 * sizeof(GLfloat), (const void *)(2 * sizeof(GLfloat)));
    glEnable(GL_BLEND);
    glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);

    for (int i = -warmup; i < frames; i++) {
        double a = now_ms();
        glClearColor(0.1f, 0.1f, 0.1f, 1.0f);
        glClear(GL_COLOR_BUFFER_BIT);
        for (int layer = 0; layer < 8; layer++) {
            glUniform1f(u_alpha, 0.25f + 0.05f * (float)((layer + i + warmup) & 7));
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        glFinish();
        double dt = now_ms() - a;
        if (i >= 0) times[i] = dt;
    }
    report_times("8layer+finish", times, frames);

    for (int i = -warmup; i < frames; i++) {
        double a = now_ms();
        glClearColor(0.1f, 0.1f, 0.1f, 1.0f);
        glClear(GL_COLOR_BUFFER_BIT);
        for (int layer = 0; layer < 8; layer++) {
            glUniform1f(u_alpha, 0.25f + 0.05f * (float)((layer + i + warmup) & 7));
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        glReadPixels(0, 0, width, height, GL_RGBA, GL_UNSIGNED_BYTE, pixels);
        double dt = now_ms() - a;
        sink += pixels[((size_t)(height / 2) * (size_t)width + (size_t)(width / 2)) * 4];
        if (i >= 0) times[i] = dt;
    }
    report_times("8layer+readback", times, frames);

    free(times);
    free(pixels);
    eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    eglDestroyContext(display, ctx);
    eglTerminate(display);
    puts("s4-zink: ok");
    return 0;
}
