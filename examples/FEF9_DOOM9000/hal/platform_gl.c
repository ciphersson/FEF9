/*
 * HELLFORGE — Cross-Platform OpenGL 3.3 Core PBR + HDR/Bloom/SSAO + Audio HAL
 * Supports Windows (Win32 + WGL + WinMM waveOut) and Linux (X11 + GLX + pthread)
 * Zero external library dependencies beyond OS system libraries.
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <stddef.h>
#include <math.h>

#ifdef _WIN32
  #define WIN32_LEAN_AND_MEAN
  #include <windows.h>
  #include <mmsystem.h>
  #include <GL/gl.h>
  #ifdef _MSC_VER
    #pragma comment(lib, "opengl32.lib")
    #pragma comment(lib, "gdi32.lib")
    #pragma comment(lib, "user32.lib")
    #pragma comment(lib, "winmm.lib")
  #endif
#else
  #include <X11/Xlib.h>
  #include <X11/keysym.h>
  #include <GL/gl.h>
  #include <GL/glx.h>
  #include <time.h>
  #include <pthread.h>
  #include <unistd.h>
  #include <signal.h>
  #include <sys/wait.h>
#endif

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

/* =========================================================================
 * OpenGL 3.3 Core constants & dynamic function pointers
 * ========================================================================= */
#ifndef GL_ARRAY_BUFFER
#define GL_ARRAY_BUFFER                   0x8892
#define GL_ELEMENT_ARRAY_BUFFER           0x8893
#define GL_STATIC_DRAW                    0x88E4
#define GL_DYNAMIC_DRAW                   0x88E8
#define GL_FRAGMENT_SHADER                0x8B30
#define GL_VERTEX_SHADER                  0x8B31
#define GL_COMPILE_STATUS                 0x8B81
#define GL_LINK_STATUS                    0x8B82
#define GL_INFO_LOG_LENGTH                0x8B84
#define GL_TEXTURE0                       0x84C0
#define GL_TEXTURE1                       0x84C1
#define GL_TEXTURE2                       0x84C2
#define GL_TEXTURE3                       0x84C3
#define GL_TEXTURE4                       0x84C4
#define GL_RED                            0x1903
#define GL_CLAMP_TO_EDGE                  0x812F
#define GL_FRAMEBUFFER                    0x8D40
#define GL_RENDERBUFFER                   0x8D41
#define GL_COLOR_ATTACHMENT0              0x8CE0
#define GL_COLOR_ATTACHMENT1              0x8CE1
#define GL_DEPTH_ATTACHMENT               0x8D00
#define GL_DEPTH_COMPONENT24              0x81A6
#define GL_FRAMEBUFFER_COMPLETE           0x8CD5
#define GL_RGBA16F                        0x881A
#define GL_HALF_FLOAT                     0x140B
#define GL_MULTISAMPLE                    0x809D
#define GL_GENERATE_MIPMAP                0x8191
#define GL_TEXTURE_MAX_ANISOTROPY_EXT     0x84FE
#define GL_SRGB8_ALPHA8                   0x8C43
#define GL_BGR                            0x80E0
#define GL_BGRA                           0x80E1
#define GL_FUNC_ADD                       0x8006
#define GL_CONSTANT_ALPHA                 0x8003
#define GL_ONE_MINUS_SRC_ALPHA            0x0303
#define GL_SRC_ALPHA                      0x0302
#define GL_ONE                            1
#define GL_DEPTH_COMPONENT                0x1902
#define GL_UNSIGNED_INT                   0x1405
#define GL_UNSIGNED_BYTE                  0x1401
#define GL_LINEAR                         0x2601
#define GL_NEAREST                        0x2600
#define GL_LINEAR_MIPMAP_LINEAR           0x2703
#define GL_REPEAT                         0x2901
#endif

#ifndef GL_VERSION_2_0
typedef char GLchar;
#endif
typedef ptrdiff_t GLsizeiptr_hf;
typedef ptrdiff_t GLintptr_hf;

typedef void   (APIENTRY *PFN_glGenVertexArrays)(GLsizei, GLuint*);
typedef void   (APIENTRY *PFN_glBindVertexArray)(GLuint);
typedef void   (APIENTRY *PFN_glDeleteVertexArrays)(GLsizei, const GLuint*);
typedef void   (APIENTRY *PFN_glGenBuffers)(GLsizei, GLuint*);
typedef void   (APIENTRY *PFN_glBindBuffer)(GLenum, GLuint);
typedef void   (APIENTRY *PFN_glDeleteBuffers)(GLsizei, const GLuint*);
typedef void   (APIENTRY *PFN_glBufferData)(GLenum, GLsizeiptr_hf, const void*, GLenum);
typedef void   (APIENTRY *PFN_glBufferSubData)(GLenum, GLintptr_hf, GLsizeiptr_hf, const void*);
typedef void   (APIENTRY *PFN_glEnableVertexAttribArray)(GLuint);
typedef void   (APIENTRY *PFN_glVertexAttribPointer)(GLuint, GLint, GLenum, GLboolean, GLsizei, const void*);
typedef GLuint (APIENTRY *PFN_glCreateShader)(GLenum);
typedef void   (APIENTRY *PFN_glDeleteShader)(GLuint);
typedef void   (APIENTRY *PFN_glShaderSource)(GLuint, GLsizei, const GLchar* const*, const GLint*);
typedef void   (APIENTRY *PFN_glCompileShader)(GLuint);
typedef void   (APIENTRY *PFN_glGetShaderiv)(GLuint, GLenum, GLint*);
typedef void   (APIENTRY *PFN_glGetShaderInfoLog)(GLuint, GLsizei, GLsizei*, GLchar*);
typedef GLuint (APIENTRY *PFN_glCreateProgram)(void);
typedef void   (APIENTRY *PFN_glDeleteProgram)(GLuint);
typedef void   (APIENTRY *PFN_glAttachShader)(GLuint, GLuint);
typedef void   (APIENTRY *PFN_glLinkProgram)(GLuint);
typedef void   (APIENTRY *PFN_glGetProgramiv)(GLuint, GLenum, GLint*);
typedef void   (APIENTRY *PFN_glGetProgramInfoLog)(GLuint, GLsizei, GLsizei*, GLchar*);
typedef void   (APIENTRY *PFN_glUseProgram)(GLuint);
typedef GLint  (APIENTRY *PFN_glGetUniformLocation)(GLuint, const GLchar*);
typedef void   (APIENTRY *PFN_glUniform1i)(GLint, GLint);
typedef void   (APIENTRY *PFN_glUniform1f)(GLint, GLfloat);
typedef void   (APIENTRY *PFN_glUniform2f)(GLint, GLfloat, GLfloat);
typedef void   (APIENTRY *PFN_glUniform3f)(GLint, GLfloat, GLfloat, GLfloat);
typedef void   (APIENTRY *PFN_glUniform4f)(GLint, GLfloat, GLfloat, GLfloat, GLfloat);
typedef void   (APIENTRY *PFN_glUniform3fv)(GLint, GLsizei, const GLfloat*);
typedef void   (APIENTRY *PFN_glUniform4fv)(GLint, GLsizei, const GLfloat*);
typedef void   (APIENTRY *PFN_glUniformMatrix4fv)(GLint, GLsizei, GLboolean, const GLfloat*);
typedef void   (APIENTRY *PFN_glActiveTexture)(GLenum);
typedef void   (APIENTRY *PFN_glGenerateMipmap)(GLenum);
typedef void   (APIENTRY *PFN_glGenFramebuffers)(GLsizei, GLuint*);
typedef void   (APIENTRY *PFN_glBindFramebuffer)(GLenum, GLuint);
typedef void   (APIENTRY *PFN_glDeleteFramebuffers)(GLsizei, const GLuint*);
typedef void   (APIENTRY *PFN_glFramebufferTexture2D)(GLenum, GLenum, GLenum, GLuint, GLint);
typedef GLenum (APIENTRY *PFN_glCheckFramebufferStatus)(GLenum);
typedef void   (APIENTRY *PFN_glDrawBuffers)(GLsizei, const GLenum*);
typedef void   (APIENTRY *PFN_glGenRenderbuffers)(GLsizei, GLuint*);
typedef void   (APIENTRY *PFN_glBindRenderbuffer)(GLenum, GLuint);
typedef void   (APIENTRY *PFN_glRenderbufferStorage)(GLenum, GLenum, GLsizei, GLsizei);
typedef void   (APIENTRY *PFN_glFramebufferRenderbuffer)(GLenum, GLenum, GLenum, GLuint);

#ifdef _WIN32
typedef HGLRC (WINAPI *PFN_wglCreateContextAttribsARB)(HDC, HGLRC, const int*);
typedef BOOL  (WINAPI *PFN_wglSwapIntervalEXT)(int);
#ifndef WGL_CONTEXT_MAJOR_VERSION_ARB
#define WGL_CONTEXT_MAJOR_VERSION_ARB             0x2091
#define WGL_CONTEXT_MINOR_VERSION_ARB             0x2092
#define WGL_CONTEXT_PROFILE_MASK_ARB              0x9126
#define WGL_CONTEXT_CORE_PROFILE_BIT_ARB          0x00000001
#endif
#else
typedef GLXContext (*PFN_glXCreateContextAttribsARB)(Display*, GLXFBConfig, GLXContext, Bool, const int*);
#ifndef GLX_CONTEXT_MAJOR_VERSION_ARB
#define GLX_CONTEXT_MAJOR_VERSION_ARB             0x2091
#define GLX_CONTEXT_MINOR_VERSION_ARB             0x2092
#define GLX_CONTEXT_PROFILE_MASK_ARB              0x9126
#define GLX_CONTEXT_CORE_PROFILE_BIT_ARB          0x00000001
#endif
#endif

static PFN_glGenVertexArrays        p_glGenVertexArrays;
static PFN_glBindVertexArray        p_glBindVertexArray;
static PFN_glDeleteVertexArrays     p_glDeleteVertexArrays;
static PFN_glGenBuffers             p_glGenBuffers;
static PFN_glBindBuffer             p_glBindBuffer;
static PFN_glDeleteBuffers          p_glDeleteBuffers;
static PFN_glBufferData             p_glBufferData;
static PFN_glBufferSubData          p_glBufferSubData;
static PFN_glEnableVertexAttribArray p_glEnableVertexAttribArray;
static PFN_glVertexAttribPointer    p_glVertexAttribPointer;
static PFN_glCreateShader           p_glCreateShader;
static PFN_glDeleteShader           p_glDeleteShader;
static PFN_glShaderSource           p_glShaderSource;
static PFN_glCompileShader          p_glCompileShader;
static PFN_glGetShaderiv            p_glGetShaderiv;
static PFN_glGetShaderInfoLog       p_glGetShaderInfoLog;
static PFN_glCreateProgram          p_glCreateProgram;
static PFN_glDeleteProgram          p_glDeleteProgram;
static PFN_glAttachShader           p_glAttachShader;
static PFN_glLinkProgram            p_glLinkProgram;
static PFN_glGetProgramiv           p_glGetProgramiv;
static PFN_glGetProgramInfoLog      p_glGetProgramInfoLog;
static PFN_glUseProgram             p_glUseProgram;
static PFN_glGetUniformLocation     p_glGetUniformLocation;
static PFN_glUniform1i              p_glUniform1i;
static PFN_glUniform1f              p_glUniform1f;
static PFN_glUniform2f              p_glUniform2f;
static PFN_glUniform3f              p_glUniform3f;
static PFN_glUniform4f              p_glUniform4f;
static PFN_glUniform3fv             p_glUniform3fv;
static PFN_glUniform4fv             p_glUniform4fv;
static PFN_glUniformMatrix4fv       p_glUniformMatrix4fv;
static PFN_glActiveTexture          p_glActiveTexture;
static PFN_glGenerateMipmap         p_glGenerateMipmap;
static PFN_glGenFramebuffers        p_glGenFramebuffers;
static PFN_glBindFramebuffer        p_glBindFramebuffer;
static PFN_glDeleteFramebuffers     p_glDeleteFramebuffers;
static PFN_glFramebufferTexture2D   p_glFramebufferTexture2D;
static PFN_glCheckFramebufferStatus p_glCheckFramebufferStatus;
static PFN_glDrawBuffers            p_glDrawBuffers;
static PFN_glGenRenderbuffers       p_glGenRenderbuffers;
static PFN_glBindRenderbuffer       p_glBindRenderbuffer;
static PFN_glRenderbufferStorage    p_glRenderbufferStorage;
static PFN_glFramebufferRenderbuffer p_glFramebufferRenderbuffer;

static void *hf_get_proc(const char *name) {
#ifdef _WIN32
    void *p = (void*)wglGetProcAddress(name);
    if (!p || p == (void*)1 || p == (void*)2 || p == (void*)3 || p == (void*)-1) {
        HMODULE mod = GetModuleHandleA("opengl32.dll");
        if (mod) p = (void*)GetProcAddress(mod, name);
    }
    return p;
#else
    return (void*)glXGetProcAddressARB((const GLubyte*)name);
#endif
}

static int hf_load_gl(void) {
    #define LOAD(fn) p_##fn = (PFN_##fn)hf_get_proc(#fn); if (!p_##fn) { fprintf(stderr, "[GL] Missing %s\n", #fn); return 0; }
    LOAD(glGenVertexArrays)
    LOAD(glBindVertexArray)
    LOAD(glDeleteVertexArrays)
    LOAD(glGenBuffers)
    LOAD(glBindBuffer)
    LOAD(glDeleteBuffers)
    LOAD(glBufferData)
    LOAD(glBufferSubData)
    LOAD(glEnableVertexAttribArray)
    LOAD(glVertexAttribPointer)
    LOAD(glCreateShader)
    LOAD(glDeleteShader)
    LOAD(glShaderSource)
    LOAD(glCompileShader)
    LOAD(glGetShaderiv)
    LOAD(glGetShaderInfoLog)
    LOAD(glCreateProgram)
    LOAD(glDeleteProgram)
    LOAD(glAttachShader)
    LOAD(glLinkProgram)
    LOAD(glGetProgramiv)
    LOAD(glGetProgramInfoLog)
    LOAD(glUseProgram)
    LOAD(glGetUniformLocation)
    LOAD(glUniform1i)
    LOAD(glUniform1f)
    LOAD(glUniform2f)
    LOAD(glUniform3f)
    LOAD(glUniform4f)
    LOAD(glUniform3fv)
    LOAD(glUniform4fv)
    LOAD(glUniformMatrix4fv)
    LOAD(glActiveTexture)
    LOAD(glGenerateMipmap)
    LOAD(glGenFramebuffers)
    LOAD(glBindFramebuffer)
    LOAD(glDeleteFramebuffers)
    LOAD(glFramebufferTexture2D)
    LOAD(glCheckFramebufferStatus)
    LOAD(glDrawBuffers)
    LOAD(glGenRenderbuffers)
    LOAD(glBindRenderbuffer)
    LOAD(glRenderbufferStorage)
    LOAD(glFramebufferRenderbuffer)
    #undef LOAD
    return 1;
}

/* =========================================================================
 * Vector & Matrix Math (Column-Major 4x4 for GLSL)
 * ========================================================================= */
typedef struct { float x, y, z; } Vec3;
typedef struct { float m[16]; } Mat4;

static Vec3 v3(float x, float y, float z) { Vec3 r = {x, y, z}; return r; }
static Vec3 v3_sub(Vec3 a, Vec3 b) { return v3(a.x - b.x, a.y - b.y, a.z - b.z); }
static Vec3 v3_cross(Vec3 a, Vec3 b) {
    return v3(a.y*b.z - a.z*b.y, a.z*b.x - a.x*b.z, a.x*b.y - a.y*b.x);
}
static float v3_dot(Vec3 a, Vec3 b) { return a.x*b.x + a.y*b.y + a.z*b.z; }
static Vec3 v3_norm(Vec3 a) {
    float l = sqrtf(a.x*a.x + a.y*a.y + a.z*a.z);
    if (l < 1e-6f) return v3(0, 1, 0);
    return v3(a.x/l, a.y/l, a.z/l);
}

static Mat4 mat4_identity(void) {
    Mat4 r;
    memset(&r, 0, sizeof(r));
    r.m[0] = r.m[5] = r.m[10] = r.m[15] = 1.0f;
    return r;
}

static Mat4 mat4_mul(Mat4 a, Mat4 b) {
    Mat4 r;
    for (int c = 0; c < 4; c++) {
        for (int row = 0; row < 4; row++) {
            float s = 0.0f;
            for (int k = 0; k < 4; k++) s += a.m[k*4 + row] * b.m[c*4 + k];
            r.m[c*4 + row] = s;
        }
    }
    return r;
}

static Mat4 mat4_translate(float x, float y, float z) {
    Mat4 r = mat4_identity();
    r.m[12] = x; r.m[13] = y; r.m[14] = z;
    return r;
}

static Mat4 mat4_scale(float x, float y, float z) {
    Mat4 r = mat4_identity();
    r.m[0] = x; r.m[5] = y; r.m[10] = z;
    return r;
}

static Mat4 mat4_rot_x(float a) {
    Mat4 r = mat4_identity();
    float c = cosf(a), s = sinf(a);
    r.m[5] = c; r.m[6] = s; r.m[9] = -s; r.m[10] = c;
    return r;
}

static Mat4 mat4_rot_y(float a) {
    Mat4 r = mat4_identity();
    float c = cosf(a), s = sinf(a);
    r.m[0] = c; r.m[2] = -s; r.m[8] = s; r.m[10] = c;
    return r;
}

static Mat4 mat4_rot_z(float a) {
    Mat4 r = mat4_identity();
    float c = cosf(a), s = sinf(a);
    r.m[0] = c; r.m[1] = s; r.m[4] = -s; r.m[5] = c;
    return r;
}

static Mat4 mat4_perspective(float fov_rad, float aspect, float zn, float zf) {
    Mat4 r;
    memset(&r, 0, sizeof(r));
    float f = 1.0f / tanf(fov_rad * 0.5f);
    r.m[0] = f / aspect;
    r.m[5] = f;
    r.m[10] = (zf + zn) / (zn - zf);
    r.m[11] = -1.0f;
    r.m[14] = (2.0f * zf * zn) / (zn - zf);
    return r;
}

static Mat4 mat4_look_dir(Vec3 eye, Vec3 fwd, Vec3 up_hint) {
    Vec3 f = v3_norm(fwd);
    Vec3 s = v3_norm(v3_cross(f, up_hint));
    Vec3 u = v3_cross(s, f);
    Mat4 r = mat4_identity();
    r.m[0] = s.x; r.m[4] = s.y; r.m[8]  = s.z;
    r.m[1] = u.x; r.m[5] = u.y; r.m[9]  = u.z;
    r.m[2] = -f.x; r.m[6] = -f.y; r.m[10] = -f.z;
    r.m[12] = -v3_dot(s, eye);
    r.m[13] = -v3_dot(u, eye);
    r.m[14] = v3_dot(f, eye);
    return r;
}

/* =========================================================================
 * Procedural Audio Synthesizer (Zero External Dependencies)
 * ========================================================================= */
#define AUDIO_RATE 22050
#define MAX_VOICES 12
typedef struct {
    int active;
    int kind;
    float t;
    float dur;
    float phase;
    uint32_t rng;
} AudioVoice;

static AudioVoice g_voices[MAX_VOICES];
static int g_audio_ready = 0;
static volatile int g_bgm_mp3_active = 0;
static volatile int g_bgm_vol_pct = 80;
static volatile int g_sfx_vol_pct = 85;
static float g_music_intensity = 0.35f;
static double g_music_time = 0.0;
static float g_mus_phase = 0.0f;
static float g_mus_sub = 0.0f;
static uint32_t g_mus_rng = 0xCAFEBABEu;

void hal_set_music_intensity(double intensity) {
    float v = (float)intensity;
    if (v < 0.0f) v = 0.0f;
    if (v > 1.0f) v = 1.0f;
    g_music_intensity = v;
}

static float music_sample(float dt) {
    /* 132 BPM Argent-style drop-D industrial metal synth */
    g_music_time += (double)dt;
    double beat = g_music_time * (132.0 / 60.0);
    int step = ((int)floor(beat * 4.0)) & 15;
    double frac = fmod(beat * 4.0, 1.0);
    float intens = g_music_intensity;

    static const float riff[16] = {
        36.71f, 36.71f, 0.0f,   36.71f, 38.89f, 36.71f, 0.0f,   43.65f,
        36.71f, 36.71f, 51.91f, 49.00f, 36.71f, 0.0f,   38.89f, 36.71f
    };
    float f = riff[step];
    float bass = 0.0f;
    if (f > 1.0f) {
        g_mus_phase += 2.0f * (float)M_PI * f * dt;
        g_mus_sub   += 2.0f * (float)M_PI * (f * 2.0f) * dt;
        float env = (float)exp(-frac * 4.8);
        float saw = 2.0f * (float)fmod(g_mus_phase / (2.0 * M_PI), 1.0) - 1.0f;
        float raw = sinf(g_mus_phase) * 0.7f + saw * 0.45f + sinf(g_mus_sub) * 0.35f;
        bass = tanhf(raw * (2.2f + intens * 3.8f)) * env * (0.28f + intens * 0.34f);
    }

    float kick = 0.0f;
    if (step == 0 || step == 4 || step == 8 || step == 12 || step == 14) {
        float kf = 115.0f * (float)exp(-frac * 18.0) + 42.0f;
        kick = sinf((float)frac * 2.0f * (float)M_PI * kf * 0.08f) * (float)exp(-frac * 10.0) * (0.35f + intens * 0.35f);
    }

    g_mus_rng = g_mus_rng * 1664525u + 1013904223u;
    float ns = ((float)(g_mus_rng >> 8) / 8388608.0f) - 1.0f;
    float snare = 0.0f;
    if ((step == 4 || step == 12) && intens > 0.2f) {
        snare = ns * (float)exp(-frac * 14.0) * intens * 0.45f;
    }
    float hat = 0.0f;
    if ((step & 1) == 1 && intens > 0.35f) {
        hat = ns * (float)exp(-frac * 32.0) * intens * 0.16f;
    }
    return (bass + kick + snare + hat) * 0.26f;
}

static float voice_sample(AudioVoice *v, float dt) {
    if (!v->active) return 0.0f;
    v->t += dt;
    if (v->t >= v->dur) { v->active = 0; return 0.0f; }
    float u = v->t / v->dur;
    v->rng = v->rng * 1664525u + 1013904223u;
    float noise = ((float)(v->rng >> 8) / 8388608.0f) - 1.0f;
    float out = 0.0f;
    switch (v->kind) {
        case 0: { /* Combat Shotgun: crisp transient crack + low boom + pump clack */
            float boom_f = 135.0f * expf(-u * 9.0f) + 36.0f;
            v->phase += 2.0f * (float)M_PI * boom_f * dt;
            float env_n = expf(-u * 14.0f);
            float env_b = expf(-u * 6.5f);
            out = noise * env_n * 0.75f + sinf(v->phase) * env_b * 0.85f;
            if (u > 0.58f && u < 0.72f) out += noise * 0.22f * sinf((u - 0.58f) * 80.0f);
            break;
        }
        case 1: { /* Heavy Plasma Rifle: punchy sci-fi sweep */
            float f = 1400.0f * expf(-u * 12.0f) + 180.0f;
            v->phase += 2.0f * (float)M_PI * f * dt;
            float env = (1.0f - u) * expf(-u * 5.0f);
            out = (sinf(v->phase) * 0.65f + (sinf(v->phase * 2.0f) > 0 ? 0.25f : -0.25f) + noise * 0.2f) * env;
            break;
        }
        case 2: { /* BFG / Hellforge Railgun: seismic bass drop + harmonic whine */
            float f = 620.0f * expf(-u * 4.5f) + 42.0f;
            v->phase += 2.0f * (float)M_PI * f * dt;
            float env = expf(-u * 2.2f);
            out = (sinf(v->phase) * 0.8f + tanhf(sinf(v->phase * 1.5f) * 2.5f) * 0.35f + noise * expf(-u * 8.0f) * 0.55f) * env;
            break;
        }
        case 3: { /* Enemy hit */
            float f = 280.0f * (1.0f - u * 0.6f);
            v->phase += 2.0f * (float)M_PI * f * dt;
            out = (sinf(v->phase) * 0.45f + noise * 0.45f) * expf(-u * 16.0f);
            break;
        }
        case 4: { /* Enemy death roar */
            float f = 150.0f * expf(-u * 2.2f) + 55.0f;
            v->phase += 2.0f * (float)M_PI * f * dt;
            float mod = 0.5f + 0.5f * sinf(v->t * 60.0f);
            out = (tanhf(sinf(v->phase) * 3.0f) * 0.55f * mod + noise * 0.4f) * (1.0f - u);
            break;
        }
        case 5: { /* Player hurt */
            float f = 110.0f * expf(-u * 6.0f) + 45.0f;
            v->phase += 2.0f * (float)M_PI * f * dt;
            out = (sinf(v->phase) * 0.7f + noise * 0.35f) * expf(-u * 8.0f);
            break;
        }
        case 6: { /* Pickup harmonic chime */
            float f = (u < 0.35f) ? 523.25f : ((u < 0.65f) ? 659.25f : 783.99f);
            v->phase += 2.0f * (float)M_PI * f * dt;
            out = sinf(v->phase) * (1.0f - u) * 0.4f;
            break;
        }
        case 8: { /* Glory Kill brutal crunch + seismic sub drop */
            float f = 180.0f * expf(-u * 6.5f) + 34.0f;
            v->phase += 2.0f * (float)M_PI * f * dt;
            float snap = (u < 0.18f) ? noise * 0.9f : noise * expf(-(u - 0.18f) * 8.0f) * 0.6f;
            out = (tanhf(sinf(v->phase) * 3.5f) * 0.85f * expf(-u * 3.2f) + snap * 0.7f);
            break;
        }
        case 9: { /* Chaingun metallic punch */
            float f = 220.0f * expf(-u * 14.0f) + 72.0f;
            v->phase += 2.0f * (float)M_PI * f * dt;
            out = (sinf(v->phase) * 0.65f + noise * 0.55f) * expf(-u * 18.0f);
            break;
        }
        case 10: { /* Rocket launch whoosh / heavy explosion */
            float f = 92.0f * expf(-u * 3.8f) + 28.0f;
            v->phase += 2.0f * (float)M_PI * f * dt;
            out = (sinf(v->phase) * 0.85f * expf(-u * 2.8f) + noise * expf(-u * 4.5f) * 0.75f);
            break;
        }
        case 11: { /* FEF9-Blade / Chainsaw visceral metallic grind */
            float f = 78.0f + sinf(v->t * 95.0f) * 26.0f;
            v->phase += 2.0f * (float)M_PI * f * dt;
            float saw = 2.0f * (float)fmod(v->phase / (2.0 * M_PI), 1.0) - 1.0f;
            out = (tanhf(saw * 3.2f) * 0.60f + noise * 0.38f) * (1.0f - u * 0.4f);
            break;
        }
        case 12: { /* Classic Doom intermission tally tick */
            v->phase += 2.0f * (float)M_PI * 1080.0f * dt;
            out = sinf(v->phase) * expf(-u * 24.0f) * 0.45f;
            break;
        }
        default: { /* Door / portal resonance */
            float f = 90.0f + 180.0f * u;
            v->phase += 2.0f * (float)M_PI * f * dt;
            out = (sinf(v->phase) * 0.35f + noise * 0.15f) * sinf(u * (float)M_PI);
            break;
        }
    }
    return out;
}

static void mix_audio(int16_t *dst, int frames) {
    float dt = 1.0f / (float)AUDIO_RATE;
    float mg = (float)g_bgm_vol_pct / 100.0f;
    float sg = (float)g_sfx_vol_pct / 100.0f;
    for (int i = 0; i < frames; i++) {
        float s = g_bgm_mp3_active ? 0.0f : (music_sample(dt) * mg);
        for (int k = 0; k < MAX_VOICES; k++) {
            if (g_voices[k].active) s += voice_sample(&g_voices[k], dt) * sg;
        }
        s = tanhf(s * 0.82f);
        dst[i] = (int16_t)(s * 27000.0f);
    }
}

void hal_play_sound(int sound_id) {
    if (!g_audio_ready) return;
    int slot = 0;
    float best_rem = -1.0f;
    for (int i = 0; i < MAX_VOICES; i++) {
        if (!g_voices[i].active) { slot = i; break; }
        float rem = g_voices[i].t / (g_voices[i].dur + 0.001f);
        if (rem > best_rem) { best_rem = rem; slot = i; }
    }
    AudioVoice *v = &g_voices[slot];
    v->active = 1;
    v->kind = sound_id;
    v->t = 0.0f;
    v->phase = 0.0f;
    v->rng = 0x9E3779B9u ^ (uint32_t)(sound_id * 7919 + slot * 131);
    switch (sound_id) {
        case 0: v->dur = 0.48f; break;
        case 1: v->dur = 0.16f; break;
        case 2: v->dur = 0.85f; break;
        case 3: v->dur = 0.11f; break;
        case 4: v->dur = 0.55f; break;
        case 5: v->dur = 0.25f; break;
        case 6: v->dur = 0.28f; break;
        case 8: v->dur = 0.58f; break;
        case 9: v->dur = 0.09f; break;
        case 10: v->dur = 0.72f; break;
        case 11: v->dur = 0.13f; break;
        case 12: v->dur = 0.055f; break;
        default: v->dur = 0.65f; break;
    }
}

#ifdef _WIN32
static HWAVEOUT g_wave = NULL;
static HANDLE g_audio_thread = NULL;
static volatile LONG g_audio_stop = 0;
#define WIN_ABUFS 4
#define WIN_ASAMPLES 512
static WAVEHDR g_whdr[WIN_ABUFS];
static int16_t g_wbuf[WIN_ABUFS][WIN_ASAMPLES];

static DWORD WINAPI audio_thread_proc(LPVOID param) {
    (void)param;
    int idx = 0;
    while (!g_audio_stop) {
        if (g_whdr[idx].dwFlags & WHDR_DONE) {
            mix_audio(g_wbuf[idx], WIN_ASAMPLES);
            waveOutWrite(g_wave, &g_whdr[idx], sizeof(WAVEHDR));
            idx = (idx + 1) % WIN_ABUFS;
        } else {
            Sleep(4);
        }
    }
    return 0;
}

static void audio_init(void) {
    WAVEFORMATEX wfx;
    memset(&wfx, 0, sizeof(wfx));
    wfx.wFormatTag = WAVE_FORMAT_PCM;
    wfx.nChannels = 1;
    wfx.nSamplesPerSec = AUDIO_RATE;
    wfx.wBitsPerSample = 16;
    wfx.nBlockAlign = 2;
    wfx.nAvgBytesPerSec = AUDIO_RATE * 2;
    if (waveOutOpen(&g_wave, WAVE_MAPPER, &wfx, 0, 0, CALLBACK_NULL) != MMSYSERR_NOERROR) {
        g_wave = NULL;
        return;
    }
    for (int i = 0; i < WIN_ABUFS; i++) {
        memset(&g_whdr[i], 0, sizeof(WAVEHDR));
        memset(g_wbuf[i], 0, sizeof(g_wbuf[i]));
        g_whdr[i].lpData = (LPSTR)g_wbuf[i];
        g_whdr[i].dwBufferLength = WIN_ASAMPLES * 2;
        waveOutPrepareHeader(g_wave, &g_whdr[i], sizeof(WAVEHDR));
        g_whdr[i].dwFlags |= WHDR_DONE;
    }
    g_audio_stop = 0;
    g_audio_ready = 1;
    g_audio_thread = CreateThread(NULL, 0, audio_thread_proc, NULL, 0, NULL);
}

static void audio_shutdown(void) {
    if (!g_wave) return;
    g_audio_stop = 1;
    g_audio_ready = 0;
    if (g_audio_thread) {
        WaitForSingleObject(g_audio_thread, 500);
        CloseHandle(g_audio_thread);
        g_audio_thread = NULL;
    }
    waveOutReset(g_wave);
    for (int i = 0; i < WIN_ABUFS; i++) waveOutUnprepareHeader(g_wave, &g_whdr[i], sizeof(WAVEHDR));
    waveOutClose(g_wave);
    g_wave = NULL;
}
#else
static void audio_init(void) { g_audio_ready = 0; }
static void audio_shutdown(void) { g_audio_ready = 0; }
#endif

/* =========================================================================
 * External MP3 Soundtrack Manager (Main Thread Only)
 * Track 1 = music/loading_screen.mp3 (Splash / Main Menu / Settings / About)
 * Track 2 = music/d1.mp3             (In-Game Combat, ducked while Paused)
 * Falls back cleanly to procedural synth if MP3 files are absent.
 * ========================================================================= */
static int g_bgm_initialized = 0;
static int g_bgm_current_track = 0;
static int g_bgm_current_vol = -1;
static int g_bgm_has_load = 0;
static int g_bgm_has_game = 0;

#ifdef _WIN32
static int resolve_music_path(const char *fname, char *out, int out_sz) {
    char exe_dir[MAX_PATH];
    DWORD n = GetModuleFileNameA(NULL, exe_dir, (DWORD)sizeof(exe_dir));
    if (n > 0 && n < sizeof(exe_dir)) {
        char *slash = strrchr(exe_dir, '\\');
        char *fslash = strrchr(exe_dir, '/');
        if (fslash && (!slash || fslash > slash)) slash = fslash;
        if (slash) *slash = '\0';

        snprintf(out, (size_t)out_sz, "%s\\music\\%s", exe_dir, fname);
        if (GetFileAttributesA(out) != INVALID_FILE_ATTRIBUTES) return 1;
    }

    snprintf(out, (size_t)out_sz, "music\\%s", fname);
    if (GetFileAttributesA(out) != INVALID_FILE_ATTRIBUTES) {
        char full[MAX_PATH];
        DWORD fn = GetFullPathNameA(out, (DWORD)sizeof(full), full, NULL);
        if (fn > 0 && fn < sizeof(full)) {
            strncpy(out, full, (size_t)out_sz - 1);
            out[out_sz - 1] = '\0';
        }
        return 1;
    }

    if (n > 0 && n < sizeof(exe_dir)) {
        snprintf(out, (size_t)out_sz, "%s\\..\\music\\%s", exe_dir, fname);
        if (GetFileAttributesA(out) != INVALID_FILE_ATTRIBUTES) {
            char full[MAX_PATH];
            DWORD fn = GetFullPathNameA(out, (DWORD)sizeof(full), full, NULL);
            if (fn > 0 && fn < sizeof(full)) {
                strncpy(out, full, (size_t)out_sz - 1);
                out[out_sz - 1] = '\0';
            }
            return 1;
        }
    }
    return 0;
}

static int bgm_mci_open(const char *alias, const char *path) {
    char cmd[MAX_PATH + 128];
    snprintf(cmd, sizeof(cmd), "open \"%s\" type mpegvideo alias %s", path, alias);
    MCIERROR err = mciSendStringA(cmd, NULL, 0, NULL);
    if (err != 0) {
        char errbuf[256];
        mciGetErrorStringA(err, errbuf, (UINT)sizeof(errbuf));
        fprintf(stderr, "[AUDIO] MCI open failed (%s): %s\n", alias, errbuf);
        fflush(stderr);
        return 0;
    }
    printf("[AUDIO] Loaded MP3: %s\n", path);
    fflush(stdout);
    return 1;
}

static int extract_embedded_mp3_win(int res_id, const char *tmp_name, char *out_path, int out_sz) {
    HRSRC hr = FindResourceA(NULL, MAKEINTRESOURCEA(res_id), RT_RCDATA);
    if (!hr) return 0;
    HGLOBAL hg = LoadResource(NULL, hr);
    if (!hg) return 0;
    DWORD sz = SizeofResource(NULL, hr);
    const unsigned char *ptr = (const unsigned char*)LockResource(hg);
    if (!ptr || sz == 0) return 0;

    char tdir[MAX_PATH];
    DWORD tn = GetTempPathA((DWORD)sizeof(tdir), tdir);
    if (tn == 0 || tn >= sizeof(tdir)) return 0;
    snprintf(out_path, (size_t)out_sz, "%sfef9_doom9000_%s", tdir, tmp_name);

    /* Reuse cached temp MP3 if exact byte size already matches */
    WIN32_FILE_ATTRIBUTE_DATA fad;
    if (GetFileAttributesExA(out_path, GetFileExInfoStandard, &fad) &&
        fad.nFileSizeHigh == 0 && fad.nFileSizeLow == sz) {
        return 1;
    }

    FILE *fp = fopen(out_path, "wb");
    if (!fp) return 0;
    size_t written = fwrite(ptr, 1, (size_t)sz, fp);
    fclose(fp);
    return (written == (size_t)sz) ? 1 : 0;
}

static void bgm_init(void) {
    if (g_bgm_initialized) return;
    g_bgm_initialized = 1;
    g_bgm_current_track = 0;
    g_bgm_current_vol = -1;
    g_bgm_has_load = 0;
    g_bgm_has_game = 0;
    g_bgm_mp3_active = 0;

    char path[MAX_PATH];
    if (resolve_music_path("loading_screen.mp3", path, (int)sizeof(path)) ||
        extract_embedded_mp3_win(102, "loading_screen.mp3", path, (int)sizeof(path))) {
        g_bgm_has_load = bgm_mci_open("bgm_load", path);
    } else {
        printf("[AUDIO] Optional MP3 not found: music/loading_screen.mp3\n");
        fflush(stdout);
    }
    if (resolve_music_path("d1.mp3", path, (int)sizeof(path)) ||
        extract_embedded_mp3_win(103, "d1.mp3", path, (int)sizeof(path))) {
        g_bgm_has_game = bgm_mci_open("bgm_game", path);
    } else {
        printf("[AUDIO] Optional MP3 not found: music/d1.mp3\n");
        fflush(stdout);
    }
}

static void bgm_set_track(int track_id, int ducked) {
    if (!g_bgm_initialized || (!g_bgm_has_load && !g_bgm_has_game)) return;
    int vol = (ducked ? 5 : 10) * (int)g_bgm_vol_pct;
    if (vol < 0) vol = 0;
    if (vol > 1000) vol = 1000;

    if (track_id != g_bgm_current_track) {
        if (g_bgm_current_track == 1 && g_bgm_has_load) {
            mciSendStringA("stop bgm_load", NULL, 0, NULL);
        } else if (g_bgm_current_track == 2 && g_bgm_has_game) {
            mciSendStringA("stop bgm_game", NULL, 0, NULL);
        }

        if (track_id == 1 && g_bgm_has_load) {
            mciSendStringA("seek bgm_load to start", NULL, 0, NULL);
            if (mciSendStringA("play bgm_load repeat", NULL, 0, NULL) == 0) {
                g_bgm_mp3_active = 1;
                g_bgm_current_track = 1;
                printf("[AUDIO] Playing track 1 (loading_screen.mp3)\n");
                fflush(stdout);
            } else {
                g_bgm_mp3_active = 0;
                g_bgm_current_track = 0;
            }
        } else if (track_id == 2 && g_bgm_has_game) {
            mciSendStringA("seek bgm_game to start", NULL, 0, NULL);
            if (mciSendStringA("play bgm_game repeat", NULL, 0, NULL) == 0) {
                g_bgm_mp3_active = 1;
                g_bgm_current_track = 2;
                printf("[AUDIO] Playing track 2 (d1.mp3)\n");
                fflush(stdout);
            } else {
                g_bgm_mp3_active = 0;
                g_bgm_current_track = 0;
            }
        } else {
            g_bgm_mp3_active = 0;
            g_bgm_current_track = 0;
        }
        g_bgm_current_vol = -1;
    }

    if (g_bgm_mp3_active && vol != g_bgm_current_vol) {
        const char *alias = (g_bgm_current_track == 1) ? "bgm_load" : "bgm_game";
        char cmd[96];
        snprintf(cmd, sizeof(cmd), "setaudio %s volume to %d", alias, vol);
        mciSendStringA(cmd, NULL, 0, NULL);
        g_bgm_current_vol = vol;
    }
}

static void bgm_apply_volume(int ducked) {
    if (!g_bgm_initialized || !g_bgm_mp3_active) return;
    g_bgm_current_vol = -1;
    bgm_set_track(g_bgm_current_track, ducked);
}

static void bgm_shutdown(void) {
    if (!g_bgm_initialized) return;
    if (g_bgm_has_load) {
        mciSendStringA("stop bgm_load", NULL, 0, NULL);
        mciSendStringA("close bgm_load", NULL, 0, NULL);
        g_bgm_has_load = 0;
    }
    if (g_bgm_has_game) {
        mciSendStringA("stop bgm_game", NULL, 0, NULL);
        mciSendStringA("close bgm_game", NULL, 0, NULL);
        g_bgm_has_game = 0;
    }
    g_bgm_mp3_active = 0;
    g_bgm_current_track = 0;
    g_bgm_current_vol = -1;
    g_bgm_initialized = 0;
}
#else
static pid_t g_bgm_pid = -1;
static char g_bgm_path_load[1024];
static char g_bgm_path_game[1024];

static int resolve_music_path_linux(const char *fname, char *out, int out_sz) {
    snprintf(out, (size_t)out_sz, "music/%s", fname);
    if (access(out, R_OK) == 0) return 1;

    char exe[1024];
    ssize_t n = readlink("/proc/self/exe", exe, sizeof(exe) - 1);
    if (n > 0) {
        exe[n] = '\0';
        char *slash = strrchr(exe, '/');
        if (slash) *slash = '\0';
        snprintf(out, (size_t)out_sz, "%s/music/%s", exe, fname);
        if (access(out, R_OK) == 0) return 1;
        snprintf(out, (size_t)out_sz, "%s/../music/%s", exe, fname);
        if (access(out, R_OK) == 0) return 1;
    }
    return 0;
}

static void bgm_stop_proc(void) {
    if (g_bgm_pid > 0) {
        kill(g_bgm_pid, SIGTERM);
        waitpid(g_bgm_pid, NULL, 0);
        g_bgm_pid = -1;
    }
}

extern const unsigned char g_emb_face_start[];
extern const unsigned char g_emb_face_end[];
extern const unsigned char g_emb_load_start[];
extern const unsigned char g_emb_load_end[];
extern const unsigned char g_emb_d1_start[];
extern const unsigned char g_emb_d1_end[];

static int extract_embedded_mp3_linux(const unsigned char *start, const unsigned char *end, const char *tmp_name, char *out_path, int out_sz) {
    size_t sz = (size_t)(end - start);
    if (sz == 0) return 0;
    snprintf(out_path, (size_t)out_sz, "/tmp/fef9_doom9000_%s", tmp_name);
    FILE *chk = fopen(out_path, "rb");
    if (chk) {
        fseek(chk, 0, SEEK_END);
        long csz = ftell(chk);
        fclose(chk);
        if (csz >= 0 && (size_t)csz == sz) return 1;
    }
    FILE *fp = fopen(out_path, "wb");
    if (!fp) return 0;
    size_t wr = fwrite(start, 1, sz, fp);
    fclose(fp);
    return (wr == sz) ? 1 : 0;
}

static void bgm_init(void) {
    if (g_bgm_initialized) return;
    g_bgm_initialized = 1;
    g_bgm_current_track = 0;
    g_bgm_current_vol = -1;
    g_bgm_mp3_active = 0;
    g_bgm_has_load = resolve_music_path_linux("loading_screen.mp3", g_bgm_path_load, (int)sizeof(g_bgm_path_load))
                  || extract_embedded_mp3_linux(g_emb_load_start, g_emb_load_end, "loading_screen.mp3", g_bgm_path_load, (int)sizeof(g_bgm_path_load));
    g_bgm_has_game = resolve_music_path_linux("d1.mp3", g_bgm_path_game, (int)sizeof(g_bgm_path_game))
                  || extract_embedded_mp3_linux(g_emb_d1_start, g_emb_d1_end, "d1.mp3", g_bgm_path_game, (int)sizeof(g_bgm_path_game));
    if (g_bgm_has_load) printf("[AUDIO] Loaded MP3: %s\n", g_bgm_path_load);
    if (g_bgm_has_game) printf("[AUDIO] Loaded MP3: %s\n", g_bgm_path_game);
}

static void bgm_set_track(int track_id, int ducked) {
    (void)ducked;
    if (!g_bgm_initialized || (!g_bgm_has_load && !g_bgm_has_game)) return;
    if (track_id == g_bgm_current_track) return;

    bgm_stop_proc();
    const char *path = NULL;
    if (track_id == 1 && g_bgm_has_load) path = g_bgm_path_load;
    else if (track_id == 2 && g_bgm_has_game) path = g_bgm_path_game;

    if (!path) {
        g_bgm_mp3_active = 0;
        g_bgm_current_track = 0;
        return;
    }

    pid_t pid = fork();
    if (pid == 0) {
        execlp("mpg123", "mpg123", "-q", "--loop", "-1", path, (char*)NULL);
        execlp("ffplay", "ffplay", "-nodisp", "-autoexit", "-loop", "0", "-loglevel", "quiet", path, (char*)NULL);
        _exit(127);
    } else if (pid > 0) {
        g_bgm_pid = pid;
        g_bgm_mp3_active = 1;
        g_bgm_current_track = track_id;
    } else {
        g_bgm_mp3_active = 0;
        g_bgm_current_track = 0;
    }
}

static void bgm_shutdown(void) {
    if (!g_bgm_initialized) return;
    bgm_stop_proc();
    g_bgm_mp3_active = 0;
    g_bgm_current_track = 0;
    g_bgm_current_vol = -1;
    g_bgm_has_load = 0;
    g_bgm_has_game = 0;
    g_bgm_initialized = 0;
}
#endif

/* =========================================================================
 * Platform Window & Input State
 * ========================================================================= */
#define KEY_W       (1 << 0)
#define KEY_S       (1 << 1)
#define KEY_A       (1 << 2)
#define KEY_D       (1 << 3)
#define KEY_JUMP    (1 << 4)
#define KEY_DASH    (1 << 5)
#define KEY_FIRE    (1 << 6)
#define KEY_USE     (1 << 7)
#define KEY_W1      (1 << 8)
#define KEY_W2      (1 << 9)
#define KEY_W3      (1 << 10)
#define KEY_RESTART (1 << 11)
#define KEY_QUIT    (1 << 12)
#define KEY_LEFT    (1 << 13)
#define KEY_RIGHT   (1 << 14)
#define KEY_ALTFIRE (1 << 15)
#define KEY_GLORY   (1 << 16)
#define KEY_W4      (1 << 17)
#define KEY_W5      (1 << 18)
#define KEY_W6      (1 << 19)

static int g_win_w = 1280;
static int g_win_h = 720;
static int g_screenshot_mode = 0;
static int g_keys_mask = 0;
static double g_mouse_dx = 0.0;
static double g_mouse_dy = 0.0;
static int g_should_close = 0;

/* Persistent Video/Audio Settings & Remappable Keybindings */
typedef struct {
    int preset;       /* 0=LOW, 1=MED, 2=HIGH, 3=ULTRA RTX */
    int ray_tracing;  /* 0=OFF, 1=ON */
    int bloom;        /* 0=OFF, 1=ON */
    int ssao;         /* 0=OFF, 1=ON */
    int res_scale;    /* 50, 75, 100 */
    int vsync;        /* 0=OFF, 1=ON */
    int fov;          /* 70, 78, 90, 100 */
    int music_vol;    /* 0..100 */
    int sfx_vol;      /* 0..100 */
    int binds[8];     /* FWD, BACK, STRAFE L, STRAFE R, JUMP, DASH, GLORY, USE */
} HellforgeCfg;

/* Extended HUD / Status Bar / Intermission / Leaderboard State */
static int    g_st_keys = 0;
static double g_st_berserk_t = 0.0;
static int    g_st_face_ev = 0;
static double g_st_face_ev_t = 0.0;
static int    g_st_sec_f = 0;
static int    g_st_sec_t = 0;
static int    g_banner_id = 0;
static double g_banner_t = 0.0;

static int    g_int_lvl = 0, g_int_kills = 0, g_int_tot_e = 1, g_int_sec_f = 0, g_int_sec_t = 0;
static int    g_int_max_combo = 1, g_int_score = 0;
static double g_int_lvl_t = 0.0, g_int_par_t = 60.0, g_int_anim_t = 0.0;

typedef struct { int diff; int score; int lvl; double time_s; } LbEntry;
static LbEntry g_lb_camp[5];
static int g_lb_camp_n = 0;
static LbEntry g_lb_sr[5];
static int g_lb_sr_n = 0;
static int g_lb_loaded = 0;

static void lb_load(void) {
    if (g_lb_loaded) return;
    g_lb_loaded = 1;
    g_lb_camp_n = 0; g_lb_sr_n = 0;
    FILE *fp = fopen("fef9_doom9000_scores.txt", "rb");
    if (!fp) return;
    int nc = 0, ns = 0;
    if (fscanf(fp, "%d %d", &nc, &ns) == 2) {
        if (nc < 0) nc = 0; if (nc > 5) nc = 5;
        if (ns < 0) ns = 0; if (ns > 5) ns = 5;
        for (int i = 0; i < nc; i++) {
            if (fscanf(fp, "%d %d %d %lf", &g_lb_camp[i].diff, &g_lb_camp[i].score, &g_lb_camp[i].lvl, &g_lb_camp[i].time_s) == 4) g_lb_camp_n++;
        }
        for (int i = 0; i < ns; i++) {
            if (fscanf(fp, "%d %d %d %lf", &g_lb_sr[i].diff, &g_lb_sr[i].score, &g_lb_sr[i].lvl, &g_lb_sr[i].time_s) == 4) g_lb_sr_n++;
        }
    }
    fclose(fp);
}

static void lb_save(void) {
    FILE *fp = fopen("fef9_doom9000_scores.txt", "wb");
    if (!fp) return;
    fprintf(fp, "%d %d\n", g_lb_camp_n, g_lb_sr_n);
    for (int i = 0; i < g_lb_camp_n; i++) fprintf(fp, "%d %d %d %.2f\n", g_lb_camp[i].diff, g_lb_camp[i].score, g_lb_camp[i].lvl, g_lb_camp[i].time_s);
    for (int i = 0; i < g_lb_sr_n; i++) fprintf(fp, "%d %d %d %.2f\n", g_lb_sr[i].diff, g_lb_sr[i].score, g_lb_sr[i].lvl, g_lb_sr[i].time_s);
    fclose(fp);
}

void hal_set_status_extra(int key_mask, double berserk_t, int face_ev, double face_ev_t, int secrets_f, int secrets_t) {
    g_st_keys = key_mask;
    g_st_berserk_t = berserk_t;
    g_st_face_ev = face_ev;
    g_st_face_ev_t = face_ev_t;
    g_st_sec_f = secrets_f;
    g_st_sec_t = secrets_t;
}

void hal_set_banner(int banner_id, double timer) {
    g_banner_id = banner_id;
    g_banner_t = timer;
}

void hal_set_intermission(int level, int kills, int total_e, int sec_f, int sec_t,
                          double lvl_t, double par_t, int max_combo, int score, double anim_t) {
    g_int_lvl = level; g_int_kills = kills; g_int_tot_e = total_e > 0 ? total_e : 1;
    g_int_sec_f = sec_f; g_int_sec_t = sec_t;
    g_int_lvl_t = lvl_t; g_int_par_t = par_t > 1.0 ? par_t : 60.0;
    g_int_max_combo = max_combo; g_int_score = score; g_int_anim_t = anim_t;
}

void hal_submit_score(int mode, int diff, int score, double time_s, int level) {
    lb_load();
    LbEntry e = { diff, score, level, time_s };
    if (mode == 0) {
        int pos = g_lb_camp_n < 5 ? g_lb_camp_n : 5;
        if (pos == 5 && score <= g_lb_camp[4].score) return;
        for (int i = 0; i < g_lb_camp_n; i++) {
            if (score > g_lb_camp[i].score) { pos = i; break; }
        }
        if (g_lb_camp_n < 5) g_lb_camp_n++;
        for (int i = g_lb_camp_n - 1; i > pos; i--) g_lb_camp[i] = g_lb_camp[i - 1];
        g_lb_camp[pos] = e;
    } else {
        int pos = g_lb_sr_n < 5 ? g_lb_sr_n : 5;
        if (pos == 5 && (level < g_lb_sr[4].lvl || (level == g_lb_sr[4].lvl && time_s >= g_lb_sr[4].time_s))) return;
        for (int i = 0; i < g_lb_sr_n; i++) {
            if (level > g_lb_sr[i].lvl || (level == g_lb_sr[i].lvl && time_s < g_lb_sr[i].time_s)) { pos = i; break; }
        }
        if (g_lb_sr_n < 5) g_lb_sr_n++;
        for (int i = g_lb_sr_n - 1; i > pos; i--) g_lb_sr[i] = g_lb_sr[i - 1];
        g_lb_sr[pos] = e;
    }
    lb_save();
}

static HellforgeCfg g_cfg;
static int g_cfg_inited = 0;
static int g_menu_event = 0; /* 1=UP, 2=DOWN, 3=LEFT, 4=RIGHT, 5=ENTER, 6=ESC */
static int g_rebind_slot = -1;
static int g_ui_screen = 0;  /* 0=none, 1=main, 2=settings, 3=about, 4=pause */
static int g_ui_cursor = 0;
static int g_ui_paused = 0;
static int g_sr_active = 0;
static double g_sr_time = 0.0;
static int g_sr_floor = 1;
static int g_sr_seed = 1337;
static int g_hud_diff = 1;   /* 0=EASY, 1=MED, 2=HARD, 3=INSANE */
static int g_hud_god = 0;    /* 1=GOD MODE active */
static int g_god_triggered = 0;
static int g_code_buf[16];
static int g_code_len = 0;

static void code_push_tok(int tok) {
    if (g_code_len < 16) {
        g_code_buf[g_code_len++] = tok;
    } else {
        for (int i = 0; i < 15; i++) g_code_buf[i] = g_code_buf[i + 1];
        g_code_buf[15] = tok;
    }
    /* User code: UP DOWN LEFT RIGHT A B A ENTER */
    static const int seq_user[8] = {1, 2, 3, 4, 5, 6, 5, 7};
    /* Classic Konami: UP UP DOWN DOWN LEFT RIGHT LEFT RIGHT B A ENTER */
    static const int seq_clas[11] = {1, 1, 2, 2, 3, 4, 3, 4, 6, 5, 7};
    if (g_code_len >= 8) {
        int ok = 1;
        for (int i = 0; i < 8; i++) if (g_code_buf[g_code_len - 8 + i] != seq_user[i]) { ok = 0; break; }
        if (ok) { g_god_triggered = 1; g_code_len = 0; return; }
    }
    if (g_code_len >= 11) {
        int ok = 1;
        for (int i = 0; i < 11; i++) if (g_code_buf[g_code_len - 11 + i] != seq_clas[i]) { ok = 0; break; }
        if (ok) { g_god_triggered = 1; g_code_len = 0; return; }
    }
}

int hal_poll_god_code(void) {
    int r = g_god_triggered;
    g_god_triggered = 0;
    return r;
}

void hal_set_game_meta(int diff_id, int god_mode) {
    g_hud_diff = diff_id;
    g_hud_god = god_mode;
}

static void cfg_default_binds(void) {
#ifdef _WIN32
    g_cfg.binds[0] = 'W';
    g_cfg.binds[1] = 'S';
    g_cfg.binds[2] = 'A';
    g_cfg.binds[3] = 'D';
    g_cfg.binds[4] = VK_SPACE;
    g_cfg.binds[5] = VK_SHIFT;
    g_cfg.binds[6] = 'F';
    g_cfg.binds[7] = 'E';
#else
    g_cfg.binds[0] = XK_w;
    g_cfg.binds[1] = XK_s;
    g_cfg.binds[2] = XK_a;
    g_cfg.binds[3] = XK_d;
    g_cfg.binds[4] = XK_space;
    g_cfg.binds[5] = XK_Shift_L;
    g_cfg.binds[6] = XK_f;
    g_cfg.binds[7] = XK_e;
#endif
}

static void cfg_apply_preset(int p) {
    g_cfg.preset = p;
    if (p == 0) { g_cfg.ray_tracing = 0; g_cfg.bloom = 0; g_cfg.ssao = 0; g_cfg.res_scale = 50; }
    else if (p == 1) { g_cfg.ray_tracing = 0; g_cfg.bloom = 1; g_cfg.ssao = 0; g_cfg.res_scale = 75; }
    else if (p == 2) { g_cfg.ray_tracing = 0; g_cfg.bloom = 1; g_cfg.ssao = 1; g_cfg.res_scale = 100; }
    else { g_cfg.ray_tracing = 1; g_cfg.bloom = 1; g_cfg.ssao = 1; g_cfg.res_scale = 100; }
}

static void cfg_save(void) {
    FILE *fp = fopen("fef9_doom9000_cfg.txt", "wb");
    if (!fp) return;
    fprintf(fp, "%d %d %d %d %d %d %d", g_cfg.preset, g_cfg.ray_tracing, g_cfg.bloom, g_cfg.ssao, g_cfg.res_scale, g_cfg.vsync, g_cfg.fov);
    for (int i = 0; i < 8; i++) fprintf(fp, " %d", g_cfg.binds[i]);
    fprintf(fp, " %d %d\n", g_cfg.music_vol, g_cfg.sfx_vol);
    fclose(fp);
}

static void cfg_init(void) {
    if (g_cfg_inited) return;
    g_cfg_inited = 1;
    cfg_apply_preset(3);
    g_cfg.vsync = 1;
    g_cfg.fov = 78;
    g_cfg.music_vol = 80;
    g_cfg.sfx_vol = 85;
    cfg_default_binds();
    FILE *fp = fopen("fef9_doom9000_cfg.txt", "rb");
    if (fp) {
        int vals[17];
        int cnt = 0;
        for (int i = 0; i < 17; i++) {
            if (fscanf(fp, "%d", &vals[i]) != 1) break;
            cnt++;
        }
        fclose(fp);
        if (cnt >= 15) {
            g_cfg.preset = vals[0]; g_cfg.ray_tracing = vals[1]; g_cfg.bloom = vals[2];
            g_cfg.ssao = vals[3]; g_cfg.res_scale = vals[4]; g_cfg.vsync = vals[5]; g_cfg.fov = vals[6];
            if (g_cfg.res_scale != 50 && g_cfg.res_scale != 75 && g_cfg.res_scale != 100) g_cfg.res_scale = 100;
            if (g_cfg.fov < 65 || g_cfg.fov > 110) g_cfg.fov = 78;
            for (int i = 0; i < 8; i++) g_cfg.binds[i] = vals[7 + i];
        }
        if (cnt >= 17) {
            g_cfg.music_vol = vals[15];
            g_cfg.sfx_vol = vals[16];
            if (g_cfg.music_vol < 0 || g_cfg.music_vol > 100) g_cfg.music_vol = 80;
            if (g_cfg.sfx_vol < 0 || g_cfg.sfx_vol > 100) g_cfg.sfx_vol = 85;
        }
    }
    g_bgm_vol_pct = g_cfg.music_vol;
    g_sfx_vol_pct = g_cfg.sfx_vol;
    lb_load();
}

static void key_label(int code, char *out, size_t n) {
#ifdef _WIN32
    if (code == VK_SPACE) { snprintf(out, n, "SPACE"); return; }
    if (code == VK_SHIFT || code == VK_LSHIFT || code == VK_RSHIFT) { snprintf(out, n, "SHIFT"); return; }
    if (code == VK_CONTROL || code == VK_LCONTROL || code == VK_RCONTROL) { snprintf(out, n, "CTRL"); return; }
    if (code == VK_TAB) { snprintf(out, n, "TAB"); return; }
    if (code == VK_UP) { snprintf(out, n, "UP"); return; }
    if (code == VK_DOWN) { snprintf(out, n, "DOWN"); return; }
    if (code == VK_LEFT) { snprintf(out, n, "LEFT"); return; }
    if (code == VK_RIGHT) { snprintf(out, n, "RIGHT"); return; }
    if (code >= 'A' && code <= 'Z') { snprintf(out, n, "%c", (char)code); return; }
    if (code >= '0' && code <= '9') { snprintf(out, n, "%c", (char)code); return; }
    snprintf(out, n, "K%d", code);
#else
    if (code == XK_space) { snprintf(out, n, "SPACE"); return; }
    if (code == XK_Shift_L || code == XK_Shift_R) { snprintf(out, n, "SHIFT"); return; }
    if (code == XK_Control_L || code == XK_Control_R) { snprintf(out, n, "CTRL"); return; }
    if (code == XK_Tab) { snprintf(out, n, "TAB"); return; }
    if (code == XK_Up) { snprintf(out, n, "UP"); return; }
    if (code == XK_Down) { snprintf(out, n, "DOWN"); return; }
    if (code == XK_Left) { snprintf(out, n, "LEFT"); return; }
    if (code == XK_Right) { snprintf(out, n, "RIGHT"); return; }
    const char *s = XKeysymToString((KeySym)code);
    if (s) snprintf(out, n, "%s", s);
    else snprintf(out, n, "K%d", code);
#endif
}

int hal_get_menu_event(void) { int e = g_menu_event; g_menu_event = 0; return e; }
void hal_begin_rebind(int slot) { if (slot >= 0 && slot < 8) g_rebind_slot = slot; }
int hal_is_rebinding(void) { return g_rebind_slot >= 0 ? 1 : 0; }
void hal_reset_binds(void) { cfg_default_binds(); cfg_save(); }
double hal_get_cfg_fov(void) { return (double)g_cfg.fov; }
void hal_request_quit(void) { g_should_close = 1; }
void hal_set_ui_overlay(int screen_id, int cursor, int paused) {
    g_ui_screen = screen_id;
    g_ui_cursor = cursor;
    g_ui_paused = paused;
    if (!g_screenshot_mode && g_bgm_initialized) {
        bgm_set_track((screen_id == 0 || screen_id == 4) ? 2 : 1, (screen_id == 4) ? 1 : 0);
    }
}
void hal_set_speedrun_hud(int active, double run_time, int floor_num, int seed) {
    g_sr_active = active;
    g_sr_time = run_time;
    g_sr_floor = floor_num;
    g_sr_seed = seed;
}

static void apply_vsync(void) {
#ifdef _WIN32
    PFN_wglSwapIntervalEXT swapInterval = (PFN_wglSwapIntervalEXT)wglGetProcAddress("wglSwapIntervalEXT");
    if (swapInterval) swapInterval((g_screenshot_mode || !g_cfg.vsync) ? 0 : 1);
#endif
}

void hal_step_video_opt(int opt, int dir) {
    if (opt == 0) {
        int np = (g_cfg.preset + dir + 4) % 4;
        cfg_apply_preset(np);
    } else if (opt == 1) { g_cfg.ray_tracing = !g_cfg.ray_tracing; }
    else if (opt == 2) { g_cfg.bloom = !g_cfg.bloom; }
    else if (opt == 3) { g_cfg.ssao = !g_cfg.ssao; }
    else if (opt == 4) {
        int scales[3] = {50, 75, 100};
        int cur = g_cfg.res_scale == 50 ? 0 : (g_cfg.res_scale == 75 ? 1 : 2);
        cur = (cur + dir + 3) % 3;
        g_cfg.res_scale = scales[cur];
    } else if (opt == 5) {
        g_cfg.vsync = !g_cfg.vsync;
        apply_vsync();
    } else if (opt == 6) {
        int fovs[4] = {70, 78, 90, 100};
        int cur = 1;
        for (int i = 0; i < 4; i++) if (g_cfg.fov == fovs[i]) cur = i;
        cur = (cur + dir + 4) % 4;
        g_cfg.fov = fovs[cur];
    } else if (opt == 7) {
        g_cfg.music_vol += dir * 10;
        if (g_cfg.music_vol < 0) g_cfg.music_vol = 0;
        if (g_cfg.music_vol > 100) g_cfg.music_vol = 100;
        g_bgm_vol_pct = g_cfg.music_vol;
#ifdef _WIN32
        bgm_apply_volume((g_ui_screen == 4) ? 1 : 0);
#endif
    } else if (opt == 8) {
        g_cfg.sfx_vol += dir * 10;
        if (g_cfg.sfx_vol < 0) g_cfg.sfx_vol = 0;
        if (g_cfg.sfx_vol > 100) g_cfg.sfx_vol = 100;
        g_sfx_vol_pct = g_cfg.sfx_vol;
    }
    cfg_save();
}

#ifdef _WIN32
static HWND g_hwnd = NULL;
static HDC  g_hdc  = NULL;
static HGLRC g_hglrc = NULL;
static LARGE_INTEGER g_qpc_freq;
static LARGE_INTEGER g_qpc_last;
static int g_mouse_locked = 0;

static void win_update_key(WPARAM vk, int down) {
    if (down && g_rebind_slot >= 0) {
        if (vk != VK_ESCAPE) {
            g_cfg.binds[g_rebind_slot] = (int)vk;
            cfg_save();
        }
        g_rebind_slot = -1;
        return;
    }
    if (down) {
        if (vk == VK_UP) code_push_tok(1);
        else if (vk == VK_DOWN) code_push_tok(2);
        else if (vk == VK_LEFT) code_push_tok(3);
        else if (vk == VK_RIGHT) code_push_tok(4);
        else if (vk == 'A') code_push_tok(5);
        else if (vk == 'B') code_push_tok(6);
        else if (vk == VK_RETURN) code_push_tok(7);
        if (vk == VK_UP) g_menu_event = 1;
        else if (vk == VK_DOWN) g_menu_event = 2;
        else if (vk == VK_LEFT) g_menu_event = 3;
        else if (vk == VK_RIGHT) g_menu_event = 4;
        else if (vk == VK_RETURN) g_menu_event = 5;
        else if (vk == VK_ESCAPE) g_menu_event = 6;
        else if (g_ui_screen != 0) {
            if (vk == 'W') g_menu_event = 1;
            else if (vk == 'S') g_menu_event = 2;
            else if (vk == 'A') g_menu_event = 3;
            else if (vk == 'D') g_menu_event = 4;
        }
    }
    int bit = 0;
    WPARAM norm_vk = (vk == VK_LSHIFT || vk == VK_RSHIFT) ? VK_SHIFT : vk;
    if (norm_vk == (WPARAM)g_cfg.binds[0]) bit |= KEY_W;
    if (norm_vk == (WPARAM)g_cfg.binds[1]) bit |= KEY_S;
    if (norm_vk == (WPARAM)g_cfg.binds[2]) bit |= KEY_A;
    if (norm_vk == (WPARAM)g_cfg.binds[3]) bit |= KEY_D;
    if (norm_vk == (WPARAM)g_cfg.binds[4]) bit |= KEY_JUMP;
    if (norm_vk == (WPARAM)g_cfg.binds[5]) bit |= KEY_DASH;
    if (norm_vk == (WPARAM)g_cfg.binds[6]) bit |= KEY_GLORY;
    if (norm_vk == (WPARAM)g_cfg.binds[7]) bit |= KEY_USE;
    switch (vk) {
        case '1': bit |= KEY_W1; break;
        case '2': bit |= KEY_W2; break;
        case '3': bit |= KEY_W3; break;
        case '4': bit |= KEY_W4; break;
        case '5': bit |= KEY_W5; break;
        case '6': bit |= KEY_W6; break;
        case 'V': bit |= KEY_W6; break;
        case 'R': bit |= KEY_RESTART; break;
        case VK_LEFT: bit |= KEY_LEFT; break;
        case VK_RIGHT: bit |= KEY_RIGHT; break;
        case VK_UP: bit |= KEY_W; break;
        case VK_DOWN: bit |= KEY_S; break;
        default: break;
    }
    if (bit) {
        if (down) g_keys_mask |= bit;
        else g_keys_mask &= ~bit;
    }
}

static LRESULT CALLBACK hf_wndproc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
        case WM_CLOSE:
        case WM_DESTROY:
            g_should_close = 1;
            return 0;
        case WM_SIZE:
            g_win_w = LOWORD(lp); if (g_win_w < 160) g_win_w = 160;
            g_win_h = HIWORD(lp); if (g_win_h < 120) g_win_h = 120;
            return 0;
        case WM_KEYDOWN:
            win_update_key(wp, 1);
            return 0;
        case WM_KEYUP:
            win_update_key(wp, 0);
            return 0;
        case WM_LBUTTONDOWN:
            if (g_ui_screen == 0) {
                g_keys_mask |= KEY_FIRE;
                if (!g_screenshot_mode && !g_mouse_locked) {
                    g_mouse_locked = 1;
                    ShowCursor(FALSE);
                }
            }
            return 0;
        case WM_LBUTTONUP:
            g_keys_mask &= ~KEY_FIRE;
            return 0;
        case WM_RBUTTONDOWN:
            if (g_ui_screen == 0) g_keys_mask |= KEY_ALTFIRE;
            return 0;
        case WM_RBUTTONUP:
            g_keys_mask &= ~KEY_ALTFIRE;
            return 0;
        case WM_KILLFOCUS:
            g_keys_mask = 0;
            if (g_mouse_locked) { g_mouse_locked = 0; ShowCursor(TRUE); }
            return 0;
        default:
            return DefWindowProcA(hwnd, msg, wp, lp);
    }
}
#else
static Display *g_xdisp = NULL;
static Window g_xwin = 0;
static GLXContext g_glx = NULL;
static Atom g_wm_delete = 0;
static double g_last_time_linux = 0.0;
static int g_mouse_last_x = 0, g_mouse_last_y = 0, g_mouse_init = 0;

static double linux_now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec * 1e-9;
}

static void linux_update_key(KeySym ks, int down) {
    if (ks >= XK_A && ks <= XK_Z) ks = ks + (XK_a - XK_A);
    if (down && g_rebind_slot >= 0) {
        if (ks != XK_Escape) {
            g_cfg.binds[g_rebind_slot] = (int)ks;
            cfg_save();
        }
        g_rebind_slot = -1;
        return;
    }
    if (down) {
        if (ks == XK_Up) code_push_tok(1);
        else if (ks == XK_Down) code_push_tok(2);
        else if (ks == XK_Left) code_push_tok(3);
        else if (ks == XK_Right) code_push_tok(4);
        else if (ks == XK_a) code_push_tok(5);
        else if (ks == XK_b) code_push_tok(6);
        else if (ks == XK_Return || ks == XK_KP_Enter) code_push_tok(7);
        if (ks == XK_Up) g_menu_event = 1;
        else if (ks == XK_Down) g_menu_event = 2;
        else if (ks == XK_Left) g_menu_event = 3;
        else if (ks == XK_Right) g_menu_event = 4;
        else if (ks == XK_Return || ks == XK_KP_Enter) g_menu_event = 5;
        else if (ks == XK_Escape) g_menu_event = 6;
        else if (g_ui_screen != 0) {
            if (ks == XK_w) g_menu_event = 1;
            else if (ks == XK_s) g_menu_event = 2;
            else if (ks == XK_a) g_menu_event = 3;
            else if (ks == XK_d) g_menu_event = 4;
        }
    }
    int bit = 0;
    KeySym norm_ks = (ks == XK_Shift_R) ? XK_Shift_L : ks;
    if (norm_ks == (KeySym)g_cfg.binds[0]) bit |= KEY_W;
    if (norm_ks == (KeySym)g_cfg.binds[1]) bit |= KEY_S;
    if (norm_ks == (KeySym)g_cfg.binds[2]) bit |= KEY_A;
    if (norm_ks == (KeySym)g_cfg.binds[3]) bit |= KEY_D;
    if (norm_ks == (KeySym)g_cfg.binds[4]) bit |= KEY_JUMP;
    if (norm_ks == (KeySym)g_cfg.binds[5]) bit |= KEY_DASH;
    if (norm_ks == (KeySym)g_cfg.binds[6]) bit |= KEY_GLORY;
    if (norm_ks == (KeySym)g_cfg.binds[7]) bit |= KEY_USE;
    if (ks == XK_Up) bit |= KEY_W;
    else if (ks == XK_Down) bit |= KEY_S;
    else if (ks == XK_Left) bit |= KEY_LEFT;
    else if (ks == XK_Right) bit |= KEY_RIGHT;
    else if (ks == XK_1) bit |= KEY_W1;
    else if (ks == XK_2) bit |= KEY_W2;
    else if (ks == XK_3) bit |= KEY_W3;
    else if (ks == XK_4) bit |= KEY_W4;
    else if (ks == XK_5) bit |= KEY_W5;
    else if (ks == XK_6) bit |= KEY_W6;
    else if (ks == XK_v) bit |= KEY_W6;
    else if (ks == XK_r) bit |= KEY_RESTART;
    if (bit) {
        if (down) g_keys_mask |= bit;
        else g_keys_mask &= ~bit;
    }
}
#endif

/* =========================================================================
 * Procedural PBR Texture Atlas (6 materials in a 6-row x 1-col or 3x2 grid)
 * Atlas: 1536 x 1024 (3 cols x 2 rows of 512x512 tiles) -> crisp mipmapped PBR!
 *   Tile 0 (0,0): UAC Titanium Ribbed Wall (rivets, bevel panels, amber strip)
 *   Tile 1 (1,0): Obsidian Hellstone Magma (cracked lava veins, glowing seams)
 *   Tile 2 (2,0): Cyber-Gothic Brass & Steel (ornate ribbed armor, vents)
 *   Tile 3 (0,1): Industrial Diamond-Plate Floor (grating, grime, seam AO)
 *   Tile 4 (1,1): Vaulted Coffered Ceiling (tech ribs, dark steel, blue LEDs)
 *   Tile 5 (2,1): Molten Lava / Plasma Energy (turbulent glowing HDR flow)
 * ========================================================================= */
#define TILE_SZ 256
#define ATLAS_COLS 3
#define ATLAS_ROWS 2
#define ATLAS_W (TILE_SZ * ATLAS_COLS)
#define ATLAS_H (TILE_SZ * ATLAS_ROWS)

static GLuint g_tex_albedo   = 0;
static GLuint g_tex_normal   = 0;
static GLuint g_tex_orm      = 0; /* R=AO, G=Roughness, B=Metallic */
static GLuint g_tex_emissive = 0;
static GLuint g_tex_map      = 0;

static float hash2(int x, int y) {
    uint32_t h = (uint32_t)x * 374761393u + (uint32_t)y * 668265263u;
    h = (h ^ (h >> 13)) * 1274126177u;
    h = h ^ (h >> 16);
    return (float)(h & 0xFFFF) / 65535.0f;
}

static float vnoise(float x, float y, int period) {
    int ix = (int)floorf(x), iy = (int)floorf(y);
    float fx = x - floorf(x), fy = y - floorf(y);
    float ux = fx * fx * (3.0f - 2.0f * fx);
    float uy = fy * fy * (3.0f - 2.0f * fy);
    int x0 = ((ix % period) + period) % period;
    int y0 = ((iy % period) + period) % period;
    int x1 = (x0 + 1) % period;
    int y1 = (y0 + 1) % period;
    float a = hash2(x0, y0);
    float b = hash2(x1, y0);
    float c = hash2(x0, y1);
    float d = hash2(x1, y1);
    return (a*(1-ux) + b*ux)*(1-uy) + (c*(1-ux) + d*ux)*uy;
}

static float fbm_tile(float u, float v, int base_freq) {
    float sum = 0.0f, amp = 0.5f;
    int freq = base_freq;
    for (int i = 0; i < 4; i++) {
        sum += amp * vnoise(u * (float)freq, v * (float)freq, freq);
        freq *= 2;
        amp *= 0.5f;
    }
    return sum;
}

static float clampf01(float x) { return x < 0.0f ? 0.0f : (x > 1.0f ? 1.0f : x); }

static void build_pbr_atlas(void) {
    size_t npx = (size_t)ATLAS_W * (size_t)ATLAS_H;
    unsigned char *albedo   = (unsigned char*)calloc(npx * 4, 1);
    unsigned char *normal   = (unsigned char*)calloc(npx * 4, 1);
    unsigned char *orm      = (unsigned char*)calloc(npx * 4, 1);
    unsigned char *emissive = (unsigned char*)calloc(npx * 4, 1);
    float *heights = (float*)calloc((size_t)TILE_SZ * (size_t)TILE_SZ, sizeof(float));

    for (int mat = 0; mat < 6; mat++) {
        int tx = (mat % ATLAS_COLS) * TILE_SZ;
        int ty = (mat / ATLAS_COLS) * TILE_SZ;

        for (int y = 0; y < TILE_SZ; y++) {
            float v = (float)y / (float)TILE_SZ;
            for (int x = 0; x < TILE_SZ; x++) {
                float u = (float)x / (float)TILE_SZ;
                float n1 = fbm_tile(u, v, 8);
                float n2 = fbm_tile(u + 0.31f, v + 0.17f, 16);
                float r = 0.5f, g = 0.5f, b = 0.5f;
                float er = 0.0f, eg = 0.0f, eb = 0.0f;
                float ao = 1.0f, rough = 0.6f, metal = 0.2f;
                float h = 0.5f;

                if (mat == 0) {
                    /* UAC Titanium Ribbed Bulkhead */
                    float px = fmodf(u * 2.0f, 1.0f);
                    float py = v;
                    float seam_x = (px < 0.045f || px > 0.955f) ? 0.0f : 1.0f;
                    float seam_y = (py < 0.04f || py > 0.96f || fabsf(py - 0.5f) < 0.025f) ? 0.0f : 1.0f;
                    float panel = seam_x * seam_y;
                    float diag_band = (py > 0.13f && py < 0.185f) ? 1.0f : 0.0f;
                    float hazard = 0.0f;
                    if (py > 0.05f && py < 0.11f) {
                        float stripe = fmodf((u * 12.0f + v * 12.0f), 1.0f);
                        hazard = (stripe < 0.5f) ? 1.0f : 0.0f;
                    }
                    float rivet = 0.0f;
                    if (panel > 0.5f) {
                        float rx = fmodf(px * 4.0f, 1.0f) - 0.5f;
                        float ry = fmodf(py * 8.0f, 1.0f) - 0.5f;
                        float d2 = rx*rx + ry*ry;
                        if ((px < 0.14f || px > 0.86f) && d2 < 0.045f) rivet = 1.0f;
                    }
                    float grunge = 0.82f + 0.30f * n1;
                    float base = (0.36f + 0.12f * panel + 0.06f * n2) * grunge;
                    r = base * 0.88f; g = base * 0.93f; b = base * 1.02f;
                    if (py > 0.05f && py < 0.11f) {
                        r = hazard ? 0.82f * grunge : 0.12f;
                        g = hazard ? 0.54f * grunge : 0.12f;
                        b = hazard ? 0.08f * grunge : 0.13f;
                    }
                    if (diag_band > 0.5f && px > 0.12f && px < 0.88f) {
                        er = 1.0f; eg = 0.42f; eb = 0.08f;
                        r = 0.95f; g = 0.5f; b = 0.15f;
                    }
                    /* Subtle recessed cyan telemetry light on upper panel */
                    if (py > 0.72f && py < 0.76f && px > 0.25f && px < 0.75f) {
                        er = 0.1f; eg = 0.82f; eb = 1.0f;
                    }
                    /* Dark upper/lower bevel */
                    if (py < 0.04f || py > 0.96f) { r *= 0.35f; g *= 0.35f; b *= 0.38f; ao = 0.45f; }
                    else if (seam_x < 0.5f || seam_y < 0.5f) { r *= 0.45f; g *= 0.45f; b *= 0.48f; ao = 0.55f; }
                    else ao = 0.82f + 0.18f * n1;
                    rough = clampf01(0.30f + 0.38f * (1.0f - n2) + 0.20f * (1.0f - panel));
                    metal = panel > 0.5f ? 0.78f : 0.35f;
                    h = 0.25f + 0.55f * panel + 0.18f * rivet + 0.07f * n2 - 0.15f * diag_band;
                } else if (mat == 1) {
                    /* Obsidian Hellstone with Cracked Magma Veins */
                    float warp = fbm_tile(u + 0.11f, v + 0.43f, 6) * 0.22f;
                    float crack_a = fabsf(sinf((u + warp) * (float)M_PI * 4.0f) * sinf((v + warp * 1.1f) * (float)M_PI * 4.0f));
                    float vein = clampf01(1.0f - crack_a * 4.2f);
                    vein = powf(vein, 2.2f);
                    float block = (fabsf(fmodf(u * 2.0f, 1.0f) - 0.5f) > 0.47f || fabsf(fmodf(v * 4.0f, 1.0f) - 0.5f) > 0.46f) ? 0.0f : 1.0f;
                    float stone = 0.14f + 0.16f * n1 + 0.08f * n2;
                    r = stone * 1.15f; g = stone * 0.82f; b = stone * 0.78f;
                    if (block < 0.5f) { r *= 0.4f; g *= 0.4f; b *= 0.4f; ao = 0.4f; }
                    else ao = 0.72f + 0.28f * n1;
                    float glow = vein * (0.45f + 0.55f * n2);
                    er = glow * 1.0f;
                    eg = glow * glow * 0.52f;
                    eb = glow * glow * glow * 0.14f;
                    r = clampf01(r + er * 0.8f);
                    g = clampf01(g + eg * 0.6f);
                    rough = clampf01(0.75f - 0.35f * n2 - 0.35f * glow);
                    metal = 0.15f + 0.25f * n2;
                    h = 0.15f + 0.62f * block * (0.5f + 0.5f * n1) - 0.45f * vein;
                } else if (mat == 2) {
                    /* Cyber-Gothic Brass & Dark Gunmetal */
                    float rib = fabsf(sinf(u * (float)M_PI * 6.0f));
                    float arch = fabsf(u - 0.5f) * 2.0f;
                    float frame = (arch > 0.80f || v < 0.10f || v > 0.90f) ? 1.0f : 0.0f;
                    float inner = (arch < 0.52f && v > 0.22f && v < 0.78f) ? 1.0f : 0.0f;
                    float g_noise = 0.82f + 0.32f * n1;
                    if (frame > 0.5f) {
                        /* Brushed gothic brass */
                        r = 0.72f * g_noise; g = 0.50f * g_noise; b = 0.21f * g_noise;
                        metal = 0.92f; rough = 0.26f + 0.18f * n2; h = 0.85f; ao = 0.95f;
                    } else if (inner > 0.5f) {
                        /* Recessed cyber grille with crimson backlight */
                        float slats = sinf(v * (float)M_PI * 24.0f) > 0.1f ? 1.0f : 0.0f;
                        r = slats ? 0.18f * g_noise : 0.05f;
                        g = slats ? 0.19f * g_noise : 0.02f;
                        b = slats ? 0.22f * g_noise : 0.02f;
                        if (slats < 0.5f) { er = 0.95f; eg = 0.16f; eb = 0.05f; }
                        metal = 0.85f; rough = 0.35f; h = slats ? 0.50f : 0.15f; ao = slats ? 0.78f : 0.32f;
                    } else {
                        float base = 0.22f + 0.12f * rib * n1;
                        r = base * 0.92f; g = base * 0.90f; b = base * 0.96f;
                        metal = 0.80f; rough = 0.38f + 0.20f * n2; h = 0.45f + 0.20f * rib; ao = 0.70f + 0.25f * rib;
                    }
                } else if (mat == 3) {
                    /* Industrial Diamond-Plate Steel Floor */
                    float gx = fmodf(u * 4.0f, 1.0f);
                    float gy = fmodf(v * 4.0f, 1.0f);
                    float plate_seam = (gx < 0.04f || gx > 0.96f || gy < 0.04f || gy > 0.96f) ? 0.0f : 1.0f;
                    float dx = fabsf(fmodf(u * 16.0f, 1.0f) - 0.5f);
                    float dy = fabsf(fmodf(v * 16.0f, 1.0f) - 0.5f);
                    float bump = (dx + dy < 0.34f && plate_seam > 0.5f) ? 1.0f : 0.0f;
                    float oil = clampf01((n1 - 0.52f) * 3.0f);
                    float grime = 0.75f + 0.38f * n2;
                    float base = (0.20f + 0.09f * plate_seam + 0.06f * bump) * grime;
                    r = base * 0.94f; g = base * 0.97f; b = base * 1.03f;
                    if (plate_seam < 0.5f) { r *= 0.4f; g *= 0.4f; b *= 0.42f; ao = 0.42f; }
                    else ao = 0.80f + 0.20f * plate_seam;
                    metal = 0.82f - 0.25f * oil;
                    rough = clampf01(0.46f - 0.26f * oil + 0.16f * (1.0f - bump));
                    h = 0.35f * plate_seam + 0.32f * bump + 0.12f * n2;
                    /* Subtle floor trim line */
                    if ((u < 0.03f || u > 0.97f) && plate_seam > 0.5f) {
                        er = 0.08f; eg = 0.45f; eb = 0.65f;
                    }
                } else if (mat == 4) {
                    /* Vaulted Industrial Ceiling */
                    float cx = fabsf(u - 0.5f) * 2.0f;
                    float cy = fabsf(v - 0.5f) * 2.0f;
                    float edge = (cx > 0.78f || cy > 0.78f) ? 1.0f : 0.0f;
                    float light = (cx < 0.45f && cy < 0.14f) ? 1.0f : 0.0f;
                    float base = (edge > 0.5f ? 0.26f : 0.14f) * (0.85f + 0.3f * n1);
                    r = base * 0.90f; g = base * 0.95f; b = base * 1.05f;
                    metal = 0.75f; rough = 0.44f + 0.15f * n2;
                    ao = edge > 0.5f ? 0.90f : 0.65f;
                    h = edge > 0.5f ? 0.82f : 0.35f + 0.10f * n1;
                    if (light > 0.5f) {
                        r = 0.95f; g = 0.97f; b = 1.0f;
                        er = 0.92f; eg = 0.96f; eb = 1.0f;
                        rough = 0.1f; h = 0.25f;
                    }
                } else {
                    /* Molten Magma / Energy Fluid */
                    float q = fbm_tile(u + 0.2f * n1, v + 0.2f * n2, 6);
                    float flow = clampf01(q * 1.45f - 0.15f);
                    r = clampf01(0.20f + flow * 0.95f);
                    g = clampf01(flow * flow * 0.78f);
                    b = clampf01(powf(flow, 4.0f) * 0.35f);
                    er = clampf01(flow * 1.0f);
                    eg = clampf01(flow * flow * 0.68f);
                    eb = clampf01(powf(flow, 4.5f) * 0.22f);
                    metal = 0.05f; rough = 0.32f; ao = 0.9f; h = 0.2f + 0.6f * flow;
                }

                heights[y * TILE_SZ + x] = h;
                size_t oi = ((size_t)(ty + y) * ATLAS_W + (size_t)(tx + x)) * 4;
                albedo[oi+0] = (unsigned char)(clampf01(r) * 255.0f);
                albedo[oi+1] = (unsigned char)(clampf01(g) * 255.0f);
                albedo[oi+2] = (unsigned char)(clampf01(b) * 255.0f);
                albedo[oi+3] = 255;

                orm[oi+0] = (unsigned char)(clampf01(ao) * 255.0f);
                orm[oi+1] = (unsigned char)(clampf01(rough) * 255.0f);
                orm[oi+2] = (unsigned char)(clampf01(metal) * 255.0f);
                orm[oi+3] = 255;

                emissive[oi+0] = (unsigned char)(clampf01(er) * 255.0f);
                emissive[oi+1] = (unsigned char)(clampf01(eg) * 255.0f);
                emissive[oi+2] = (unsigned char)(clampf01(eb) * 255.0f);
                emissive[oi+3] = 255;
            }
        }

        /* Compute tangent-space normal map from heightfield via Sobel filter */
        float strength = (mat == 5) ? 1.8f : 4.2f;
        for (int y = 0; y < TILE_SZ; y++) {
            int ym = (y + TILE_SZ - 1) % TILE_SZ;
            int yp = (y + 1) % TILE_SZ;
            for (int x = 0; x < TILE_SZ; x++) {
                int xm = (x + TILE_SZ - 1) % TILE_SZ;
                int xp = (x + 1) % TILE_SZ;
                float tl = heights[ym*TILE_SZ + xm], tc = heights[ym*TILE_SZ + x], tr = heights[ym*TILE_SZ + xp];
                float ml = heights[y *TILE_SZ + xm],                              mr = heights[y *TILE_SZ + xp];
                float bl = heights[yp*TILE_SZ + xm], bc = heights[yp*TILE_SZ + x], br = heights[yp*TILE_SZ + xp];
                float gx = (tr + 2.0f*mr + br) - (tl + 2.0f*ml + bl);
                float gy = (bl + 2.0f*bc + br) - (tl + 2.0f*tc + tr);
                Vec3 n = v3_norm(v3(-gx * strength, -gy * strength, 1.0f));
                size_t oi = ((size_t)(ty + y) * ATLAS_W + (size_t)(tx + x)) * 4;
                normal[oi+0] = (unsigned char)(clampf01(n.x * 0.5f + 0.5f) * 255.0f);
                normal[oi+1] = (unsigned char)(clampf01(n.y * 0.5f + 0.5f) * 255.0f);
                normal[oi+2] = (unsigned char)(clampf01(n.z * 0.5f + 0.5f) * 255.0f);
                normal[oi+3] = 255;
            }
        }
    }

    GLuint *texs[4] = { &g_tex_albedo, &g_tex_normal, &g_tex_orm, &g_tex_emissive };
    unsigned char *data[4] = { albedo, normal, orm, emissive };
    for (int i = 0; i < 4; i++) {
        glGenTextures(1, texs[i]);
        glBindTexture(GL_TEXTURE_2D, *texs[i]);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, ATLAS_W, ATLAS_H, 0, GL_RGBA, GL_UNSIGNED_BYTE, data[i]);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        p_glGenerateMipmap(GL_TEXTURE_2D);
    }

    free(albedo); free(normal); free(orm); free(emissive); free(heights);
}

/* =========================================================================
 * GLSL 330 Core Shaders
 * ========================================================================= */
static GLuint compile_shader(GLenum type, const char *src, const char *label) {
    GLuint s = p_glCreateShader(type);
    p_glShaderSource(s, 1, &src, NULL);
    p_glCompileShader(s);
    GLint ok = 0;
    p_glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
    if (!ok) {
        char log[2048];
        p_glGetShaderInfoLog(s, sizeof(log), NULL, log);
        fprintf(stderr, "[SHADER ERROR] %s:\n%s\n", label, log);
    }
    return s;
}

static GLuint link_program(const char *vs, const char *fs, const char *label) {
    GLuint v = compile_shader(GL_VERTEX_SHADER, vs, label);
    GLuint f = compile_shader(GL_FRAGMENT_SHADER, fs, label);
    GLuint p = p_glCreateProgram();
    p_glAttachShader(p, v);
    p_glAttachShader(p, f);
    p_glLinkProgram(p);
    GLint ok = 0;
    p_glGetProgramiv(p, GL_LINK_STATUS, &ok);
    if (!ok) {
        char log[2048];
        p_glGetProgramInfoLog(p, sizeof(log), NULL, log);
        fprintf(stderr, "[LINK ERROR] %s:\n%s\n", label, log);
    }
    p_glDeleteShader(v);
    p_glDeleteShader(f);
    return p;
}

/* Main PBR Shader (supports both textured atlas world geometry and solid PBR meshes) */
static const char *PBR_VS =
"#version 330 core\n"
"layout(location=0) in vec3 aPos;\n"
"layout(location=1) in vec3 aNorm;\n"
"layout(location=2) in vec3 aTang;\n"
"layout(location=3) in vec2 aUV;\n"
"layout(location=4) in float aMat;\n"
"layout(location=5) in float aAO;\n"
"uniform mat4 uVP;\n"
"uniform mat4 uModel;\n"
"out vec3 vWorldPos;\n"
"out vec3 vNorm;\n"
"out vec3 vTang;\n"
"out vec2 vUV;\n"
"out float vMat;\n"
"out float vAO;\n"
"void main() {\n"
"    vec4 wp = uModel * vec4(aPos, 1.0);\n"
"    vWorldPos = wp.xyz;\n"
"    mat3 nm = mat3(uModel);\n"
"    vNorm = normalize(nm * aNorm);\n"
"    vTang = normalize(nm * aTang);\n"
"    vUV = aUV;\n"
"    vMat = aMat;\n"
"    vAO = aAO;\n"
"    gl_Position = uVP * wp;\n"
"}\n";

static const char *PBR_FS =
"#version 330 core\n"
"in vec3 vWorldPos;\n"
"in vec3 vNorm;\n"
"in vec3 vTang;\n"
"in vec2 vUV;\n"
"in float vMat;\n"
"in float vAO;\n"
"out vec4 FragColor;\n"
"uniform sampler2D uAlbedo;\n"
"uniform sampler2D uNormal;\n"
"uniform sampler2D uORM;\n"
"uniform sampler2D uEmissive;\n"
"uniform sampler2D uMapTex;\n"
"uniform int uRayTracing;\n"
"uniform int uMapW;\n"
"uniform int uMapH;\n"
"uniform vec3 uCamPos;\n"
"uniform float uTime;\n"
"uniform int uUseSolid;\n"
"uniform vec3 uSolidColor;\n"
"uniform float uSolidMetal;\n"
"uniform float uSolidRough;\n"
"uniform vec3 uSolidEmissive;\n"
"uniform float uHitFlash;\n"
"uniform vec3 uFogColor;\n"
"uniform float uFogDensity;\n"
"uniform vec3 uAmbTop;\n"
"uniform vec3 uAmbBot;\n"
"uniform float uEmissiveScale;\n"
"uniform int uNumLights;\n"
"uniform vec4 uLightPos[32];\n"   /* xyz = pos, w = radius */
"uniform vec4 uLightCol[32];\n"   /* rgb = color, w = intensity */
"const float PI = 3.14159265359;\n"
"int rt_tile(vec3 p) {\n"
"    int tx = int(floor(p.x / 3.0));\n"
"    int tz = int(floor(p.z / 3.0));\n"
"    if (tx < 0 || tz < 0 || tx >= uMapW || tz >= uMapH) return 1;\n"
"    return int(texture(uMapTex, (vec2(float(tx), float(tz)) + 0.5) / vec2(float(uMapW), float(uMapH))).r * 255.0 + 0.5);\n"
"}\n"
"float rt_shadow(vec3 ro, vec3 lp) {\n"
"    vec3 d = lp - ro;\n"
"    float maxD = length(d);\n"
"    if (maxD < 0.25) return 1.0;\n"
"    vec3 rd = d / maxD;\n"
"    float stepLen = maxD / 16.0;\n"
"    for (int i = 1; i < 15; i++) {\n"
"        vec3 p = ro + rd * (float(i) * stepLen);\n"
"        if (p.y > 0.05 && p.y < 4.1) {\n"
"            int t = rt_tile(p);\n"
"            if (t == 1 || t == 2 || t == 3) return 0.16;\n"
"        }\n"
"    }\n"
"    return 1.0;\n"
"}\n"
"vec3 rt_trace_refl(vec3 ro, vec3 rd) {\n"
"    float dt = 0.42;\n"
"    for (int i = 1; i <= 20; i++) {\n"
"        vec3 p = ro + rd * (float(i) * dt);\n"
"        if (p.y <= 0.02) {\n"
"            int ft = rt_tile(p);\n"
"            if (ft == 4) return vec3(1.85, 0.48, 0.06);\n"
"            return vec3(0.08, 0.12, 0.18);\n"
"        }\n"
"        if (p.y >= 4.15) {\n"
"            vec2 fu = fract(p.xz / 3.0);\n"
"            if (abs(fu.x - 0.5) < 0.24 && abs(fu.y - 0.5) < 0.09) return vec3(1.75, 1.85, 2.0);\n"
"            return vec3(0.10, 0.08, 0.14);\n"
"        }\n"
"        int wt = rt_tile(p);\n"
"        if (wt == 1 || wt == 2 || wt == 3) {\n"
"            float vy = fract(p.y / 4.2);\n"
"            if (wt == 3) return vec3(0.85, 0.28, 0.10);\n"
"            if (wt == 2) return vec3(0.72, 0.16, 0.08);\n"
"            if (vy > 0.70 && vy < 0.78) return vec3(0.18, 1.05, 1.45);\n"
"            if (vy > 0.12 && vy < 0.20) return vec3(1.25, 0.46, 0.08);\n"
"            return vec3(0.14, 0.18, 0.26);\n"
"        }\n"
"    }\n"
"    return uFogColor;\n"
"}\n"
"vec2 atlas_uv(vec2 uv, float mat_id) {\n"
"    float id = floor(mat_id + 0.5);\n"
"    float cx = mod(id, 3.0);\n"
"    float cy = floor(id / 3.0);\n"
"    vec2 tiled = fract(uv);\n"
"    if (id > 4.5) tiled = fract(uv + vec2(uTime * 0.08, uTime * 0.05 + sin(uv.x * 6.28 + uTime) * 0.04));\n"
"    vec2 pad = vec2(0.004);\n"
"    tiled = mix(pad, vec2(1.0) - pad, tiled);\n"
"    return (vec2(cx, cy) + tiled) / vec2(3.0, 2.0);\n"
"}\n"
"float dist_ggx(vec3 N, vec3 H, float rough) {\n"
"    float a = rough * rough;\n"
"    float a2 = a * a;\n"
"    float ndh = max(dot(N, H), 0.0);\n"
"    float d = ndh * ndh * (a2 - 1.0) + 1.0;\n"
"    return a2 / max(PI * d * d, 0.0001);\n"
"}\n"
"float geom_smith(float ndv, float ndl, float rough) {\n"
"    float r = rough + 1.0;\n"
"    float k = (r * r) / 8.0;\n"
"    float gv = ndv / (ndv * (1.0 - k) + k);\n"
"    float gl = ndl / (ndl * (1.0 - k) + k);\n"
"    return gv * gl;\n"
"}\n"
"vec3 fresnel_schlick(float cosT, vec3 F0) {\n"
"    return F0 + (1.0 - F0) * pow(clamp(1.0 - cosT, 0.0, 1.0), 5.0);\n"
"}\n"
"void main() {\n"
"    vec3 N = normalize(vNorm);\n"
"    vec3 albedo;\n"
"    vec3 emissive;\n"
"    float ao = vAO;\n"
"    float rough;\n"
"    float metal;\n"
"    if (uUseSolid == 0) {\n"
"        vec2 auv = atlas_uv(vUV, vMat);\n"
"        albedo = pow(texture(uAlbedo, auv).rgb, vec3(2.2));\n"
"        vec3 orm = texture(uORM, auv).rgb;\n"
"        ao *= orm.r;\n"
"        rough = clamp(orm.g, 0.08, 0.98);\n"
"        metal = orm.b;\n"
"        emissive = pow(texture(uEmissive, auv).rgb, vec3(2.2)) * uEmissiveScale;\n"
"        vec3 mapN = texture(uNormal, auv).rgb * 2.0 - 1.0;\n"
"        vec3 T = normalize(vTang - N * dot(N, vTang));\n"
"        vec3 B = cross(N, T);\n"
"        N = normalize(T * mapN.x + B * mapN.y + N * mapN.z);\n"
"    } else {\n"
"        albedo = pow(uSolidColor, vec3(2.2));\n"
"        rough = clamp(uSolidRough, 0.08, 0.98);\n"
"        metal = uSolidMetal;\n"
"        emissive = uSolidEmissive * uEmissiveScale;\n"
"    }\n"
"    vec3 V = normalize(uCamPos - vWorldPos);\n"
"    float ndv = max(dot(N, V), 0.001);\n"
"    vec3 F0 = mix(vec3(0.04), albedo, metal);\n"
"    vec3 Lo = vec3(0.0);\n"
"    /* Subtle key directional light for strong silhouette sculpting */\n"
"    vec3 keyDir = normalize(vec3(0.45, 0.78, 0.38));\n"
"    {\n"
"        vec3 H = normalize(V + keyDir);\n"
"        float ndl = max(dot(N, keyDir), 0.0);\n"
"        float D = dist_ggx(N, H, rough);\n"
"        float G = geom_smith(ndv, ndl, rough);\n"
"        vec3 F = fresnel_schlick(max(dot(H, V), 0.0), F0);\n"
"        vec3 kD = (vec3(1.0) - F) * (1.0 - metal);\n"
"        vec3 spec = (D * G * F) / max(4.0 * ndv * ndl, 0.001);\n"
"        Lo += (kD * albedo / PI + spec) * vec3(0.75, 0.78, 0.88) * ndl * 0.55;\n"
"    }\n"
"    /* Dynamic PBR Point Lights */\n"
"    for (int i = 0; i < uNumLights; i++) {\n"
"        vec3 lvec = uLightPos[i].xyz - vWorldPos;\n"
"        float dist = length(lvec);\n"
"        float radius = max(uLightPos[i].w, 0.5);\n"
"        if (dist > radius * 1.4) continue;\n"
"        vec3 L = lvec / max(dist, 0.001);\n"
"        vec3 H = normalize(V + L);\n"
"        float win = clamp(1.0 - pow(dist / radius, 4.0), 0.0, 1.0);\n"
"        float atten = (win * win) / (dist * dist + 0.55);\n"
"        vec3 rad = uLightCol[i].rgb * uLightCol[i].w * atten;\n"
"        float ndl = max(dot(N, L), 0.0);\n"
"        if (ndl <= 0.0) continue;\n"
"        if (uRayTracing == 1 && i < 6 && uUseSolid == 0) {\n"
"            rad *= rt_shadow(vWorldPos + N * 0.06, uLightPos[i].xyz);\n"
"        }\n"
"        float D = dist_ggx(N, H, rough);\n"
"        float G = geom_smith(ndv, ndl, rough);\n"
"        vec3 F = fresnel_schlick(max(dot(H, V), 0.0), F0);\n"
"        vec3 kD = (vec3(1.0) - F) * (1.0 - metal);\n"
"        vec3 spec = (D * G * F) / max(4.0 * ndv * ndl, 0.001);\n"
"        Lo += (kD * albedo / PI + spec) * rad * ndl;\n"
"    }\n"
"    /* Hemisphere ambient + fake IBL metallic reflection */\n"
"    float hemi = N.y * 0.5 + 0.5;\n"
"    vec3 ambColor = mix(uAmbBot, uAmbTop, hemi);\n"
"    vec3 R = reflect(-V, N);\n"
"    vec3 envRefl = mix(uAmbBot * 1.6, uAmbTop * 2.2, R.y * 0.5 + 0.5);\n"
"    if (uRayTracing == 1 && uUseSolid == 0 && metal > 0.45 && rough < 0.65) {\n"
"        vec3 rtCol = rt_trace_refl(vWorldPos + N * 0.08, R);\n"
"        envRefl = mix(envRefl, rtCol, 0.72);\n"
"    }\n"
"    vec3 F_ibl = fresnel_schlick(ndv, F0);\n"
"    vec3 ambient = (albedo * (1.0 - metal * 0.7) * ambColor + envRefl * F_ibl * (1.0 - rough * 0.75)) * ao;\n"
"    /* Subtle Ray-Traced Lava Indirect Bounce (RTGI) */\n"
"    if (uRayTracing == 1 && uUseSolid == 0) {\n"
"        if (rt_tile(vWorldPos + vec3(3,0,0)) == 4 || rt_tile(vWorldPos - vec3(3,0,0)) == 4 ||\n"
"            rt_tile(vWorldPos + vec3(0,0,3)) == 4 || rt_tile(vWorldPos - vec3(0,0,3)) == 4) {\n"
"            ambient += vec3(0.28, 0.065, 0.012) * (1.0 - clamp(vWorldPos.y / 4.2, 0.0, 0.85));\n"
"        }\n"
"    }\n"
"    /* Rim highlight for crisp AAA figure-ground separation + Glory-Kill stagger glow */\n"
"    float rim = pow(1.0 - ndv, 3.2);\n"
"    vec3 col = ambient + Lo + emissive + uFogColor * rim * 0.25 * (uUseSolid == 1 ? 1.8 : 0.4);\n"
"    if (uHitFlash > 0.01) col = mix(col, vec3(6.0, 2.2, 0.8), uHitFlash);\n"
"    else if (uHitFlash < -0.01) {\n"
"        float st = clamp(-uHitFlash, 0.0, 1.0);\n"
"        vec3 stCol = mix(vec3(0.2, 1.8, 2.8), vec3(3.2, 1.9, 0.2), 0.5 + 0.5 * sin(uTime * 16.0));\n"
"        col += stCol * (0.28 + rim * 2.1) * st;\n"
"    }\n"
"    /* Exponential volumetric distance + height fog */\n"
"    float d = length(vWorldPos - uCamPos);\n"
"    float hFactor = clamp(exp(-max(vWorldPos.y, 0.0) * 0.45), 0.25, 1.0);\n"
"    float fog = 1.0 - exp(-d * uFogDensity * (0.7 + 0.6 * hFactor));\n"
"    col = mix(col, uFogColor, clamp(fog, 0.0, 0.82));\n"
"    FragColor = vec4(col, 1.0);\n"
"}\n";

/* Simple Emissive Unlit Shader (projectiles, particles, muzzle flash) */
static const char *EMIT_VS =
"#version 330 core\n"
"layout(location=0) in vec3 aPos;\n"
"uniform mat4 uVP;\n"
"uniform mat4 uModel;\n"
"void main() { gl_Position = uVP * uModel * vec4(aPos, 1.0); }\n";

static const char *EMIT_FS =
"#version 330 core\n"
"out vec4 FragColor;\n"
"uniform vec4 uColor;\n"
"void main() { FragColor = uColor; }\n";

/* Fullscreen Quad VS */
static const char *FSQ_VS =
"#version 330 core\n"
"out vec2 vUV;\n"
"void main() {\n"
"    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);\n"
"    vUV = p;\n"
"    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n"
"}\n";

/* Bright Pass for HDR Bloom */
static const char *BRIGHT_FS =
"#version 330 core\n"
"in vec2 vUV;\n"
"out vec4 FragColor;\n"
"uniform sampler2D uTex;\n"
"void main() {\n"
"    vec3 c = texture(uTex, vUV).rgb;\n"
"    float l = dot(c, vec3(0.2126, 0.7152, 0.0722));\n"
"    float k = smoothstep(1.10, 2.25, l);\n"
"    FragColor = vec4(c * k, 1.0);\n"
"}\n";

/* Separable 9-tap Gaussian Blur */
static const char *BLUR_FS =
"#version 330 core\n"
"in vec2 vUV;\n"
"out vec4 FragColor;\n"
"uniform sampler2D uTex;\n"
"uniform vec2 uDir;\n"
"void main() {\n"
"    float w[5] = float[](0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);\n"
"    vec3 res = texture(uTex, vUV).rgb * w[0];\n"
"    for (int i = 1; i < 5; i++) {\n"
"        res += texture(uTex, vUV + uDir * float(i)).rgb * w[i];\n"
"        res += texture(uTex, vUV - uDir * float(i)).rgb * w[i];\n"
"    }\n"
"    FragColor = vec4(res, 1.0);\n"
"}\n";

/* Post-Process Composite: Depth-Edge SSAO + HDR Bloom + ACES Filmic + Vignette + CA + Grain */
static const char *COMP_FS =
"#version 330 core\n"
"in vec2 vUV;\n"
"out vec4 FragColor;\n"
"uniform sampler2D uScene;\n"
"uniform sampler2D uDepth;\n"
"uniform sampler2D uBloom;\n"
"uniform vec2 uInvRes;\n"
"uniform float uDmgFlash;\n"
"uniform float uTime;\n"
"uniform float uChroma;\n"
"uniform int uUseBloom;\n"
"uniform int uUseSSAO;\n"
"uniform float uBloomBoost;\n"
"float lin_depth(float z) {\n"
"    float n = 0.08, f = 90.0;\n"
"    return (2.0 * n * f) / (f + n - (z * 2.0 - 1.0) * (f - n));\n"
"}\n"
"vec3 aces(vec3 x) {\n"
"    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);\n"
"}\n"
"void main() {\n"
"    vec2 dir = vUV - vec2(0.5);\n"
"    float ca = (0.0012 + uChroma * 0.006 + uDmgFlash * 0.008) * dot(dir, dir) * 2.2;\n"
"    vec3 col;\n"
"    col.r = texture(uScene, vUV + dir * ca).r;\n"
"    col.g = texture(uScene, vUV).g;\n"
"    col.b = texture(uScene, vUV - dir * ca).b;\n"
"    float ao = 1.0;\n"
"    if (uUseSSAO == 1) {\n"
"        float d0 = lin_depth(texture(uDepth, vUV).r);\n"
"        float occ = 0.0;\n"
"        vec2 offs[8] = vec2[](vec2(1,0),vec2(-1,0),vec2(0,1),vec2(0,-1),vec2(0.7,0.7),vec2(-0.7,0.7),vec2(0.7,-0.7),vec2(-0.7,-0.7));\n"
"        for (int i = 0; i < 8; i++) {\n"
"            float ds = lin_depth(texture(uDepth, vUV + offs[i] * uInvRes * 5.0).r);\n"
"            float diff = d0 - ds;\n"
"            if (diff > 0.04 && diff < 1.8) occ += 1.0;\n"
"        }\n"
"        ao = 1.0 - (occ / 8.0) * 0.34;\n"
"    }\n"
"    col *= ao;\n"
"    if (uUseBloom == 1) {\n"
"        vec3 bloom = texture(uBloom, vUV).rgb;\n"
"        col += bloom * (0.56 * uBloomBoost);\n"
"    }\n"
"    /* Slight contrast & ACES Filmic */\n"
"    col = aces(col * 1.18);\n"
"    /* Cinematic color grade: cool shadows, warm highlights */\n"
"    col = mix(col * vec3(0.95, 0.98, 1.06), col * vec3(1.05, 1.01, 0.96), dot(col, vec3(0.3, 0.59, 0.11)));\n"
"    /* Subtle vignette + damage red pulse */\n"
"    float vig = 1.0 - smoothstep(0.45, 0.95, length(dir) * 1.25);\n"
"    col *= mix(0.68, 1.0, vig);\n"
"    float dEdge = smoothstep(0.18, 0.78, length(dir) * 1.4);\n"
"    col = mix(col, vec3(0.92, 0.06, 0.03), clamp(uDmgFlash * dEdge * 0.75, 0.0, 0.75));\n"
"    /* Subtle animated film grain */\n"
"    float g = fract(sin(dot(vUV * 800.0 + uTime * 17.3, vec2(12.9898, 78.233))) * 43758.5453);\n"
"    col += (g - 0.5) * 0.012;\n"
"    col = pow(clamp(col, 0.0, 1.0), vec3(1.0 / 2.2));\n"
"    FragColor = vec4(col, 1.0);\n"
"}\n";

/* 2D HUD Shader */
static const char *HUD_VS =
"#version 330 core\n"
"layout(location=0) in vec2 aPos;\n"
"layout(location=1) in vec4 aCol;\n"
"uniform vec2 uScreen;\n"
"out vec4 vCol;\n"
"void main() {\n"
"    vec2 ndc = (aPos / uScreen) * 2.0 - 1.0;\n"
"    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);\n"
"    vCol = aCol;\n"
"}\n";

static const char *HUD_FS =
"#version 330 core\n"
"in vec4 vCol;\n"
"out vec4 FragColor;\n"
"void main() { FragColor = vCol; }\n";

/* Textured 2D Sprite Shader (Doom Status Bar Face Portrait) */
static const char *HUD_TEX_VS =
"#version 330 core\n"
"layout(location=0) in vec2 aPos;\n"
"layout(location=1) in vec2 aUV;\n"
"uniform vec2 uScreen;\n"
"out vec2 vUV;\n"
"void main() {\n"
"    vec2 ndc = (aPos / uScreen) * 2.0 - 1.0;\n"
"    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);\n"
"    vUV = aUV;\n"
"}\n";

static const char *HUD_TEX_FS =
"#version 330 core\n"
"in vec2 vUV;\n"
"uniform sampler2D uTex;\n"
"uniform vec4 uTint;\n"
"out vec4 FragColor;\n"
"void main() {\n"
"    vec4 c = texture(uTex, vUV);\n"
"    FragColor = c * uTint;\n"
"}\n";

static GLuint g_prog_pbr     = 0;
static GLuint g_prog_emit    = 0;
static GLuint g_prog_bright  = 0;
static GLuint g_prog_blur    = 0;
static GLuint g_prog_comp    = 0;
static GLuint g_prog_hud     = 0;
static GLuint g_prog_hud_tex = 0;

static GLuint g_tex_faces = 0;
static GLuint g_face_vao  = 0;
static GLuint g_face_vbo  = 0;
static int    g_face_count = 0;
static int    g_face_fw = 0;
static int    g_face_fh = 0;

static int resolve_face_atlas_path(char *out, int out_sz) {
#ifdef _WIN32
    char exe_dir[MAX_PATH];
    DWORD n = GetModuleFileNameA(NULL, exe_dir, (DWORD)sizeof(exe_dir));
    if (n > 0 && n < sizeof(exe_dir)) {
        char *slash = strrchr(exe_dir, '\\');
        char *fslash = strrchr(exe_dir, '/');
        if (fslash && (!slash || fslash > slash)) slash = fslash;
        if (slash) *slash = '\0';

        snprintf(out, (size_t)out_sz, "%s\\assets\\face_atlas.rgba", exe_dir);
        if (GetFileAttributesA(out) != INVALID_FILE_ATTRIBUTES) return 1;
    }
    snprintf(out, (size_t)out_sz, "assets\\face_atlas.rgba");
    if (GetFileAttributesA(out) != INVALID_FILE_ATTRIBUTES) return 1;
    if (n > 0 && n < sizeof(exe_dir)) {
        snprintf(out, (size_t)out_sz, "%s\\..\\assets\\face_atlas.rgba", exe_dir);
        if (GetFileAttributesA(out) != INVALID_FILE_ATTRIBUTES) return 1;
    }
    return 0;
#else
    snprintf(out, (size_t)out_sz, "assets/face_atlas.rgba");
    if (access(out, R_OK) == 0) return 1;
    char exe[1024];
    ssize_t n = readlink("/proc/self/exe", exe, sizeof(exe) - 1);
    if (n > 0) {
        exe[n] = '\0';
        char *slash = strrchr(exe, '/');
        if (slash) *slash = '\0';
        snprintf(out, (size_t)out_sz, "%s/assets/face_atlas.rgba", exe);
        if (access(out, R_OK) == 0) return 1;
        snprintf(out, (size_t)out_sz, "%s/../assets/face_atlas.rgba", exe);
        if (access(out, R_OK) == 0) return 1;
    }
    return 0;
#endif
}

static int upload_face_atlas_mem(const unsigned char *buf, size_t len, const char *src_label) {
    if (!buf || len < 20 || memcmp(buf, "FEF9FACE", 8) != 0) {
        fprintf(stderr, "[HUD] Invalid face atlas header: %s\n", src_label);
        fflush(stderr);
        return 0;
    }
    uint32_t fw = 0, fh = 0, cnt = 0;
    memcpy(&fw, buf + 8, 4);
    memcpy(&fh, buf + 12, 4);
    memcpy(&cnt, buf + 16, 4);
    if (fw == 0 || fh == 0 || cnt == 0 || fw > 2048 || fh > 2048 || cnt > 32) {
        fprintf(stderr, "[HUD] Invalid face atlas dimensions: %ux%u x %u\n", fw, fh, cnt);
        fflush(stderr);
        return 0;
    }
    size_t pix_bytes = (size_t)fw * (size_t)cnt * (size_t)fh * 4;
    if (len < 20 + pix_bytes) {
        fprintf(stderr, "[HUD] Truncated face atlas data: %s\n", src_label);
        fflush(stderr);
        return 0;
    }

    if (g_tex_faces) glDeleteTextures(1, &g_tex_faces);
    glGenTextures(1, &g_tex_faces);
    glBindTexture(GL_TEXTURE_2D, g_tex_faces);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, (GLsizei)(fw * cnt), (GLsizei)fh, 0, GL_RGBA, GL_UNSIGNED_BYTE, buf + 20);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);

    g_face_fw = (int)fw;
    g_face_fh = (int)fh;
    g_face_count = (int)cnt;
    printf("[HUD] Loaded %d-stage face atlas: %s (%dx%d per frame)\n", g_face_count, src_label, g_face_fw, g_face_fh);
    fflush(stdout);
    return 1;
}

static void load_face_atlas(void) {
    char path[1024];
    if (resolve_face_atlas_path(path, (int)sizeof(path))) {
        FILE *fp = fopen(path, "rb");
        if (fp) {
            fseek(fp, 0, SEEK_END);
            long fsz = ftell(fp);
            fseek(fp, 0, SEEK_SET);
            if (fsz >= 20) {
                unsigned char *buf = (unsigned char*)malloc((size_t)fsz);
                if (buf && fread(buf, 1, (size_t)fsz, fp) == (size_t)fsz) {
                    int ok = upload_face_atlas_mem(buf, (size_t)fsz, path);
                    free(buf);
                    fclose(fp);
                    if (ok) return;
                } else {
                    free(buf);
                    fclose(fp);
                }
            } else {
                fclose(fp);
            }
        }
    }

#ifdef _WIN32
    HRSRC hr = FindResourceA(NULL, MAKEINTRESOURCEA(101), RT_RCDATA);
    if (hr) {
        HGLOBAL hg = LoadResource(NULL, hr);
        DWORD sz = SizeofResource(NULL, hr);
        const unsigned char *ptr = hg ? (const unsigned char*)LockResource(hg) : NULL;
        if (ptr && sz >= 20 && upload_face_atlas_mem(ptr, (size_t)sz, "embedded resource")) return;
    }
#else
    if ((size_t)(g_emb_face_end - g_emb_face_start) >= 20) {
        if (upload_face_atlas_mem(g_emb_face_start, (size_t)(g_emb_face_end - g_emb_face_start), "embedded resource")) return;
    }
#endif
    fprintf(stderr, "[HUD] Face atlas not found (external or embedded)\n");
    fflush(stderr);
}

/* FBOs */
static GLuint g_hdr_fbo = 0, g_hdr_col = 0, g_hdr_depth = 0;
static GLuint g_bloom_fbo[2] = {0, 0}, g_bloom_col[2] = {0, 0};
static int g_fb_w = 0, g_fb_h = 0;
static GLuint g_fsq_vao = 0;

static void destroy_fbos(void) {
    if (g_hdr_fbo) { p_glDeleteFramebuffers(1, &g_hdr_fbo); g_hdr_fbo = 0; }
    if (g_hdr_col) { glDeleteTextures(1, &g_hdr_col); g_hdr_col = 0; }
    if (g_hdr_depth) { glDeleteTextures(1, &g_hdr_depth); g_hdr_depth = 0; }
    for (int i = 0; i < 2; i++) {
        if (g_bloom_fbo[i]) { p_glDeleteFramebuffers(1, &g_bloom_fbo[i]); g_bloom_fbo[i] = 0; }
        if (g_bloom_col[i]) { glDeleteTextures(1, &g_bloom_col[i]); g_bloom_col[i] = 0; }
    }
}

static void ensure_fbos(int w, int h) {
    if (w == g_fb_w && h == g_fb_h && g_hdr_fbo) return;
    destroy_fbos();
    g_fb_w = w; g_fb_h = h;

    p_glGenFramebuffers(1, &g_hdr_fbo);
    p_glBindFramebuffer(GL_FRAMEBUFFER, g_hdr_fbo);

    glGenTextures(1, &g_hdr_col);
    glBindTexture(GL_TEXTURE_2D, g_hdr_col);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA16F, w, h, 0, GL_RGBA, GL_FLOAT, NULL);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    p_glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, g_hdr_col, 0);

    glGenTextures(1, &g_hdr_depth);
    glBindTexture(GL_TEXTURE_2D, g_hdr_depth);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_DEPTH_COMPONENT24, w, h, 0, GL_DEPTH_COMPONENT, GL_FLOAT, NULL);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    p_glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, g_hdr_depth, 0);

    if (p_glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) {
        fprintf(stderr, "[GL] HDR FBO incomplete!\n");
    }

    int bw = w / 2; if (bw < 64) bw = 64;
    int bh = h / 2; if (bh < 64) bh = 64;
    for (int i = 0; i < 2; i++) {
        p_glGenFramebuffers(1, &g_bloom_fbo[i]);
        p_glBindFramebuffer(GL_FRAMEBUFFER, g_bloom_fbo[i]);
        glGenTextures(1, &g_bloom_col[i]);
        glBindTexture(GL_TEXTURE_2D, g_bloom_col[i]);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA16F, bw, bh, 0, GL_RGBA, GL_FLOAT, NULL);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        p_glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, g_bloom_col[i], 0);
    }
    p_glBindFramebuffer(GL_FRAMEBUFFER, 0);
}

/* =========================================================================
 * Vertex Format & Geometry Builders
 * ========================================================================= */
typedef struct {
    float px, py, pz;
    float nx, ny, nz;
    float tx, ty, tz;
    float u, v;
    float mat;
    float ao;
} PbrVert;

typedef struct {
    PbrVert *data;
    int count;
    int cap;
} VertBuf;

static void vb_push(VertBuf *b, PbrVert v) {
    if (b->count >= b->cap) {
        int nc = b->cap ? b->cap * 2 : 1024;
        b->data = (PbrVert*)realloc(b->data, (size_t)nc * sizeof(PbrVert));
        b->cap = nc;
    }
    b->data[b->count++] = v;
}

static void vb_quad(VertBuf *b, Vec3 p0, Vec3 p1, Vec3 p2, Vec3 p3,
                    Vec3 n, Vec3 t, float u0, float v0, float u1, float v1,
                    float mat, float ao0, float ao1, float ao2, float ao3) {
    PbrVert a = { p0.x,p0.y,p0.z, n.x,n.y,n.z, t.x,t.y,t.z, u0,v0, mat, ao0 };
    PbrVert c = { p1.x,p1.y,p1.z, n.x,n.y,n.z, t.x,t.y,t.z, u1,v0, mat, ao1 };
    PbrVert d = { p2.x,p2.y,p2.z, n.x,n.y,n.z, t.x,t.y,t.z, u1,v1, mat, ao2 };
    PbrVert e = { p3.x,p3.y,p3.z, n.x,n.y,n.z, t.x,t.y,t.z, u0,v1, mat, ao3 };
    vb_push(b, a); vb_push(b, c); vb_push(b, d);
    vb_push(b, a); vb_push(b, d); vb_push(b, e);
}

static void vb_box(VertBuf *b, float cx, float cy, float cz, float sx, float sy, float sz, float mat) {
    float hx = sx * 0.5f, hy = sy * 0.5f, hz = sz * 0.5f;
    float x0 = cx-hx, x1 = cx+hx, y0 = cy-hy, y1 = cy+hy, z0 = cz-hz, z1 = cz+hz;
    /* +Z */
    vb_quad(b, v3(x0,y0,z1), v3(x1,y0,z1), v3(x1,y1,z1), v3(x0,y1,z1), v3(0,0,1), v3(1,0,0), 0,0,1,1, mat, 0.85f,0.85f,1,1);
    /* -Z */
    vb_quad(b, v3(x1,y0,z0), v3(x0,y0,z0), v3(x0,y1,z0), v3(x1,y1,z0), v3(0,0,-1), v3(-1,0,0), 0,0,1,1, mat, 0.85f,0.85f,1,1);
    /* +X */
    vb_quad(b, v3(x1,y0,z1), v3(x1,y0,z0), v3(x1,y1,z0), v3(x1,y1,z1), v3(1,0,0), v3(0,0,-1), 0,0,1,1, mat, 0.85f,0.85f,1,1);
    /* -X */
    vb_quad(b, v3(x0,y0,z0), v3(x0,y0,z1), v3(x0,y1,z1), v3(x0,y1,z0), v3(-1,0,0), v3(0,0,1), 0,0,1,1, mat, 0.85f,0.85f,1,1);
    /* +Y */
    vb_quad(b, v3(x0,y1,z1), v3(x1,y1,z1), v3(x1,y1,z0), v3(x0,y1,z0), v3(0,1,0), v3(1,0,0), 0,0,1,1, mat, 1,1,1,1);
    /* -Y */
    vb_quad(b, v3(x0,y0,z0), v3(x1,y0,z0), v3(x1,y0,z1), v3(x0,y0,z1), v3(0,-1,0), v3(1,0,0), 0,0,1,1, mat, 0.7f,0.7f,0.7f,0.7f);
}

static GLuint make_mesh_vao(const VertBuf *b, GLuint *out_vbo) {
    GLuint vao = 0, vbo = 0;
    p_glGenVertexArrays(1, &vao);
    p_glGenBuffers(1, &vbo);
    p_glBindVertexArray(vao);
    p_glBindBuffer(GL_ARRAY_BUFFER, vbo);
    p_glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr_hf)b->count * sizeof(PbrVert), b->data, GL_STATIC_DRAW);
    p_glEnableVertexAttribArray(0); p_glVertexAttribPointer(0, 3, GL_FLOAT, GL_FALSE, sizeof(PbrVert), (void*)offsetof(PbrVert, px));
    p_glEnableVertexAttribArray(1); p_glVertexAttribPointer(1, 3, GL_FLOAT, GL_FALSE, sizeof(PbrVert), (void*)offsetof(PbrVert, nx));
    p_glEnableVertexAttribArray(2); p_glVertexAttribPointer(2, 3, GL_FLOAT, GL_FALSE, sizeof(PbrVert), (void*)offsetof(PbrVert, tx));
    p_glEnableVertexAttribArray(3); p_glVertexAttribPointer(3, 2, GL_FLOAT, GL_FALSE, sizeof(PbrVert), (void*)offsetof(PbrVert, u));
    p_glEnableVertexAttribArray(4); p_glVertexAttribPointer(4, 1, GL_FLOAT, GL_FALSE, sizeof(PbrVert), (void*)offsetof(PbrVert, mat));
    p_glEnableVertexAttribArray(5); p_glVertexAttribPointer(5, 1, GL_FLOAT, GL_FALSE, sizeof(PbrVert), (void*)offsetof(PbrVert, ao));
    p_glBindVertexArray(0);
    if (out_vbo) *out_vbo = vbo;
    return vao;
}

static GLuint g_cube_vao = 0, g_cube_vbo = 0; static int g_cube_cnt = 0;
static GLuint g_sphere_vao = 0, g_sphere_vbo = 0; static int g_sphere_cnt = 0;
static GLuint g_world_vao = 0, g_world_vbo = 0; static int g_world_cnt = 0;

static void build_primitives(void) {
    VertBuf cb = {0};
    vb_box(&cb, 0, 0, 0, 1, 1, 1, 0);
    g_cube_cnt = cb.count;
    g_cube_vao = make_mesh_vao(&cb, &g_cube_vbo);
    free(cb.data);

    VertBuf sb = {0};
    int stacks = 12, slices = 16;
    for (int i = 0; i < stacks; i++) {
        float phi0 = (float)i / (float)stacks * (float)M_PI;
        float phi1 = (float)(i + 1) / (float)stacks * (float)M_PI;
        for (int j = 0; j < slices; j++) {
            float th0 = (float)j / (float)slices * 2.0f * (float)M_PI;
            float th1 = (float)(j + 1) / (float)slices * 2.0f * (float)M_PI;
            Vec3 p0 = v3(sinf(phi0)*cosf(th0)*0.5f, cosf(phi0)*0.5f, sinf(phi0)*sinf(th0)*0.5f);
            Vec3 p1 = v3(sinf(phi0)*cosf(th1)*0.5f, cosf(phi0)*0.5f, sinf(phi0)*sinf(th1)*0.5f);
            Vec3 p2 = v3(sinf(phi1)*cosf(th1)*0.5f, cosf(phi1)*0.5f, sinf(phi1)*sinf(th1)*0.5f);
            Vec3 p3 = v3(sinf(phi1)*cosf(th0)*0.5f, cosf(phi1)*0.5f, sinf(phi1)*sinf(th0)*0.5f);
            Vec3 n = v3_norm(v3(p0.x+p1.x+p2.x+p3.x, p0.y+p1.y+p2.y+p3.y, p0.z+p1.z+p2.z+p3.z));
            Vec3 t = v3_norm(v3(-n.z, 0, n.x + 0.001f));
            vb_quad(&sb, p0, p1, p2, p3, n, t, (float)j/slices, (float)i/stacks, (float)(j+1)/slices, (float)(i+1)/stacks, 0, 1,1,1,1);
        }
    }
    g_sphere_cnt = sb.count;
    g_sphere_vao = make_mesh_vao(&sb, &g_sphere_vbo);
    free(sb.data);
}

/* =========================================================================
 * Map Builder (Scalar FFI: hal_set_tile + hal_build_map)
 * Tile codes: 0=Floor, 1=UAC Wall, 2=Hellstone Wall, 3=Brass Pillar,
 *             4=Lava Pit, 5=Exit Portal, 6=Sliding Door
 * ========================================================================= */
#define MAX_MAP 32
static int g_tiles[MAX_MAP * MAX_MAP];
static int g_map_w = 20, g_map_h = 20, g_theme = 0;

void hal_set_tile(int x, int z, int tile) {
    if (x >= 0 && x < MAX_MAP && z >= 0 && z < MAX_MAP) {
        g_tiles[z * MAX_MAP + x] = tile;
    }
}

static int get_tile_s(int x, int z) {
    if (x < 0 || z < 0 || x >= g_map_w || z >= g_map_h) return 1;
    return g_tiles[z * MAX_MAP + x];
}

static int is_solid_wall(int t) { return t == 1 || t == 2; }

void hal_build_map(int w, int h, int theme) {
    g_map_w = w; g_map_h = h; g_theme = theme;
    if (g_world_vao) { p_glDeleteVertexArrays(1, &g_world_vao); g_world_vao = 0; }
    if (g_world_vbo) { p_glDeleteBuffers(1, &g_world_vbo); g_world_vbo = 0; }

    VertBuf wb = {0};
    const float TS = 3.0f; /* 3 meters per tile */
    const float WH = 4.2f; /* tall imposing industrial ceiling */
    int wall_default = (theme == 1) ? 1 : ((theme == 2) ? 2 : 0);

    for (int z = 0; z < h; z++) {
        for (int x = 0; x < w; x++) {
            int t = get_tile_s(x, z);
            float x0 = x * TS, x1 = (x + 1) * TS;
            float z0 = z * TS, z1 = (z + 1) * TS;
            float cx = x0 + TS * 0.5f, cz = z0 + TS * 0.5f;

            if (is_solid_wall(t)) {
                float wm = (t == 2) ? 1.0f : (float)wall_default;
                /* Emit only exposed wall faces with vertex AO gradient */
                if (!is_solid_wall(get_tile_s(x, z + 1))) {
                    vb_quad(&wb, v3(x0,0,z1), v3(x1,0,z1), v3(x1,WH,z1), v3(x0,WH,z1),
                            v3(0,0,1), v3(1,0,0), 0,0,1,1.3f, wm, 0.55f,0.55f,0.92f,0.92f);
                    vb_box(&wb, cx, 0.14f, z1 + 0.08f, TS, 0.28f, 0.16f, 2.0f);
                    vb_box(&wb, cx, WH - 0.16f, z1 + 0.08f, TS, 0.32f, 0.16f, 2.0f);
                }
                if (!is_solid_wall(get_tile_s(x, z - 1))) {
                    vb_quad(&wb, v3(x1,0,z0), v3(x0,0,z0), v3(x0,WH,z0), v3(x1,WH,z0),
                            v3(0,0,-1), v3(-1,0,0), 0,0,1,1.3f, wm, 0.55f,0.55f,0.92f,0.92f);
                    vb_box(&wb, cx, 0.14f, z0 - 0.08f, TS, 0.28f, 0.16f, 2.0f);
                    vb_box(&wb, cx, WH - 0.16f, z0 - 0.08f, TS, 0.32f, 0.16f, 2.0f);
                }
                if (!is_solid_wall(get_tile_s(x + 1, z))) {
                    vb_quad(&wb, v3(x1,0,z1), v3(x1,0,z0), v3(x1,WH,z0), v3(x1,WH,z1),
                            v3(1,0,0), v3(0,0,-1), 0,0,1,1.3f, wm, 0.55f,0.55f,0.92f,0.92f);
                    vb_box(&wb, x1 + 0.08f, 0.14f, cz, 0.16f, 0.28f, TS, 2.0f);
                    vb_box(&wb, x1 + 0.08f, WH - 0.16f, cz, 0.16f, 0.32f, TS, 2.0f);
                }
                if (!is_solid_wall(get_tile_s(x - 1, z))) {
                    vb_quad(&wb, v3(x0,0,z0), v3(x0,0,z1), v3(x0,WH,z1), v3(x0,WH,z0),
                            v3(-1,0,0), v3(0,0,1), 0,0,1,1.3f, wm, 0.55f,0.55f,0.92f,0.92f);
                    vb_box(&wb, x0 - 0.08f, 0.14f, cz, 0.16f, 0.28f, TS, 2.0f);
                    vb_box(&wb, x0 - 0.08f, WH - 0.16f, cz, 0.16f, 0.32f, TS, 2.0f);
                }
            } else {
                /* Open tile: Floor (or Lava pit) + Vaulted Ceiling */
                if (t == 4) {
                    /* Sunken glowing molten magma pit */
                    vb_quad(&wb, v3(x0,-0.32f,z1), v3(x1,-0.32f,z1), v3(x1,-0.32f,z0), v3(x0,-0.32f,z0),
                            v3(0,1,0), v3(1,0,0), 0,0,1,1, 5.0f, 1,1,1,1);
                    /* Inner stone curb around lava */
                    vb_quad(&wb, v3(x0,-0.32f,z0), v3(x1,-0.32f,z0), v3(x1,0,z0), v3(x0,0,z0), v3(0,0,1), v3(1,0,0), 0,0,1,0.2f, 1.0f, 0.5f,0.5f,0.9f,0.9f);
                    vb_quad(&wb, v3(x1,-0.32f,z1), v3(x0,-0.32f,z1), v3(x0,0,z1), v3(x1,0,z1), v3(0,0,-1), v3(-1,0,0), 0,0,1,0.2f, 1.0f, 0.5f,0.5f,0.9f,0.9f);
                    vb_quad(&wb, v3(x0,-0.32f,z1), v3(x0,-0.32f,z0), v3(x0,0,z0), v3(x0,0,z1), v3(1,0,0), v3(0,0,-1), 0,0,1,0.2f, 1.0f, 0.5f,0.5f,0.9f,0.9f);
                    vb_quad(&wb, v3(x1,-0.32f,z0), v3(x1,-0.32f,z1), v3(x1,0,z1), v3(x1,0,z0), v3(-1,0,0), v3(0,0,1), 0,0,1,0.2f, 1.0f, 0.5f,0.5f,0.9f,0.9f);
                } else {
                    float a00 = is_solid_wall(get_tile_s(x-1,z+1)) ? 0.55f : 0.95f;
                    float a10 = is_solid_wall(get_tile_s(x+1,z+1)) ? 0.55f : 0.95f;
                    float a11 = is_solid_wall(get_tile_s(x+1,z-1)) ? 0.55f : 0.95f;
                    float a01 = is_solid_wall(get_tile_s(x-1,z-1)) ? 0.55f : 0.95f;
                    vb_quad(&wb, v3(x0,0,z1), v3(x1,0,z1), v3(x1,0,z0), v3(x0,0,z0),
                            v3(0,1,0), v3(1,0,0), 0,0,1,1, 3.0f, a00,a10,a11,a01);
                }
                /* Vaulted ceiling */
                vb_quad(&wb, v3(x0,WH,z0), v3(x1,WH,z0), v3(x1,WH,z1), v3(x0,WH,z1),
                        v3(0,-1,0), v3(1,0,0), 0,0,1,1, 4.0f, 0.85f,0.85f,0.85f,0.85f);
                /* Continuous architectural ceiling beams spanning full tile */
                if (x % 2 == 0) {
                    vb_box(&wb, cx, WH - 0.15f, cz, 0.30f, 0.30f, TS, 2.0f);
                }
                if (z % 2 == 0) {
                    vb_box(&wb, cx, WH - 0.15f, cz, TS, 0.30f, 0.30f, 2.0f);
                }
                /* Detailed ornate Cyber-Gothic pillar */
                if (t == 3) {
                    vb_box(&wb, cx, 0.24f, cz, 1.45f, 0.48f, 1.45f, 2.0f);
                    vb_box(&wb, cx, WH * 0.5f, cz, 0.92f, WH - 0.92f, 0.92f, (theme == 1) ? 1.0f : 2.0f);
                    vb_box(&wb, cx, WH * 0.5f, cz, 1.12f, 0.32f, 1.12f, 0.0f);
                    vb_box(&wb, cx, WH - 0.26f, cz, 1.45f, 0.52f, 1.45f, 2.0f);
                }
                /* Exit Portal Arch frame */
                if (t == 5) {
                    vb_box(&wb, cx - 1.1f, 1.75f, cz, 0.38f, 3.5f, 0.55f, 2.0f);
                    vb_box(&wb, cx + 1.1f, 1.75f, cz, 0.38f, 3.5f, 0.55f, 2.0f);
                    vb_box(&wb, cx, 3.45f, cz, 2.75f, 0.42f, 0.65f, 2.0f);
                    vb_box(&wb, cx, 0.12f, cz, 2.6f, 0.24f, 1.2f, 2.0f);
                }
            }
        }
    }

    g_world_cnt = wb.count;
    g_world_vao = make_mesh_vao(&wb, &g_world_vbo);
    free(wb.data);

    /* Upload 2D map grid for real-time GPU ray tracing */
    static GLuint map_tex_local = 0;
    if (!map_tex_local) {
        glGenTextures(1, &map_tex_local);
        extern GLuint g_tex_map;
        g_tex_map = map_tex_local;
    }
    unsigned char map_bytes[MAX_MAP * MAX_MAP];
    for (int z = 0; z < MAX_MAP; z++) {
        for (int x = 0; x < MAX_MAP; x++) {
            map_bytes[z * MAX_MAP + x] = (unsigned char)g_tiles[z * MAX_MAP + x];
        }
    }
    glBindTexture(GL_TEXTURE_2D, map_tex_local);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RED, MAX_MAP, MAX_MAP, 0, GL_RED, GL_UNSIGNED_BYTE, map_bytes);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
}

/* =========================================================================
 * Dynamic Frame State (Lights, Doors, Entities, Particles, Weapon, HUD)
 * ========================================================================= */
#define MAX_LIGHTS 32
static float g_light_pos[MAX_LIGHTS * 4];
static float g_light_col[MAX_LIGHTS * 4];
static int g_num_lights = 0;

static Mat4 g_vp, g_view, g_proj;
static Vec3 g_cam_pos;
static float g_cam_yaw = 0.0f, g_cam_pitch = 0.0f;
static float g_time = 0.0f, g_dmg_flash = 0.0f, g_shake = 0.0f;
static float g_fog_r = 0.04f, g_fog_g = 0.06f, g_fog_b = 0.09f;

void hal_add_light(double x, double y, double z, double r, double g, double b, double intensity, double radius) {
    if (g_num_lights >= MAX_LIGHTS) return;
    int i = g_num_lights++;
    g_light_pos[i*4+0] = (float)x;
    g_light_pos[i*4+1] = (float)y;
    g_light_pos[i*4+2] = (float)z;
    g_light_pos[i*4+3] = (float)radius;
    g_light_col[i*4+0] = (float)r;
    g_light_col[i*4+1] = (float)g;
    g_light_col[i*4+2] = (float)b;
    g_light_col[i*4+3] = (float)intensity;
}

static void upload_pbr_lights(void) {
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uNumLights"), g_num_lights);
    if (g_num_lights > 0) {
        p_glUniform4fv(p_glGetUniformLocation(g_prog_pbr, "uLightPos"), g_num_lights, g_light_pos);
        p_glUniform4fv(p_glGetUniformLocation(g_prog_pbr, "uLightCol"), g_num_lights, g_light_col);
    }
}

static void draw_solid_cube(Mat4 model, float r, float g, float b, float metal, float rough, float er, float eg, float eb, float flash) {
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_pbr, "uModel"), 1, GL_FALSE, model.m);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uUseSolid"), 1);
    p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uSolidColor"), r, g, b);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uSolidMetal"), metal);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uSolidRough"), rough);
    p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uSolidEmissive"), er, eg, eb);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uHitFlash"), flash);
    p_glBindVertexArray(g_cube_vao);
    glDrawArrays(GL_TRIANGLES, 0, g_cube_cnt);
}

static void draw_solid_sphere(Mat4 model, float r, float g, float b, float metal, float rough, float er, float eg, float eb, float flash) {
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_pbr, "uModel"), 1, GL_FALSE, model.m);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uUseSolid"), 1);
    p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uSolidColor"), r, g, b);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uSolidMetal"), metal);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uSolidRough"), rough);
    p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uSolidEmissive"), er, eg, eb);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uHitFlash"), flash);
    p_glBindVertexArray(g_sphere_vao);
    glDrawArrays(GL_TRIANGLES, 0, g_sphere_cnt);
}

void hal_begin_frame(double cam_x, double cam_y, double cam_z, double yaw, double pitch,
                     double fov_deg, double time_sec, double shake, double dmg_flash) {
    int rw = (g_win_w * g_cfg.res_scale) / 100; if (rw < 160) rw = 160;
    int rh = (g_win_h * g_cfg.res_scale) / 100; if (rh < 120) rh = 120;
    ensure_fbos(rw, rh);
    g_time = (float)time_sec;
    g_dmg_flash = (float)dmg_flash;
    g_shake = (float)shake;
    g_cam_yaw = (float)yaw;
    g_cam_pitch = (float)pitch;

    float sx = sinf(g_time * 53.0f) * g_shake * 0.08f;
    float sy = cosf(g_time * 61.0f) * g_shake * 0.08f;
    g_cam_pos = v3((float)cam_x + sx, (float)cam_y + sy, (float)cam_z);

    float cp = cosf(g_cam_pitch);
    Vec3 fwd = v3(sinf(g_cam_yaw) * cp, sinf(g_cam_pitch), -cosf(g_cam_yaw) * cp);
    float aspect = (float)g_win_w / (float)(g_win_h > 0 ? g_win_h : 1);
    g_proj = mat4_perspective((float)fov_deg * (float)M_PI / 180.0f, aspect, 0.08f, 90.0f);
    g_view = mat4_look_dir(g_cam_pos, fwd, v3(0, 1, 0));
    g_vp = mat4_mul(g_proj, g_view);

    /* Theme atmosphere */
    if (g_theme == 1) { g_fog_r = 0.14f; g_fog_g = 0.035f; g_fog_b = 0.018f; }
    else if (g_theme == 2) { g_fog_r = 0.07f; g_fog_g = 0.028f; g_fog_b = 0.10f; }
    else { g_fog_r = 0.028f; g_fog_g = 0.048f; g_fog_b = 0.078f; }

    g_num_lights = 0;

    p_glBindFramebuffer(GL_FRAMEBUFFER, g_hdr_fbo);
    glViewport(0, 0, g_fb_w, g_fb_h);
    glClearColor(g_fog_r, g_fog_g, g_fog_b, 1.0f);
    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    glEnable(GL_DEPTH_TEST);
    glEnable(GL_CULL_FACE);
    glCullFace(GL_BACK);
}

/* Flush static world geometry once FEF9 has submitted all dynamic lights for this frame */
static int g_world_drawn_this_frame = 0;
void hal_flush_world(void) {
    if (g_world_drawn_this_frame) return;
    g_world_drawn_this_frame = 1;

    p_glUseProgram(g_prog_pbr);
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_pbr, "uVP"), 1, GL_FALSE, g_vp.m);
    Mat4 id = mat4_identity();
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_pbr, "uModel"), 1, GL_FALSE, id.m);
    p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uCamPos"), g_cam_pos.x, g_cam_pos.y, g_cam_pos.z);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uTime"), g_time);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uUseSolid"), 0);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uHitFlash"), 0.0f);
    p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uFogColor"), g_fog_r, g_fog_g, g_fog_b);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uFogDensity"), g_theme == 1 ? 0.036f : 0.030f);
    if (g_theme == 1) {
        p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uAmbTop"), 0.20f, 0.08f, 0.05f);
        p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uAmbBot"), 0.24f, 0.07f, 0.02f);
    } else if (g_theme == 2) {
        p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uAmbTop"), 0.14f, 0.07f, 0.20f);
        p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uAmbBot"), 0.08f, 0.03f, 0.10f);
    } else {
        p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uAmbTop"), 0.12f, 0.16f, 0.24f);
        p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uAmbBot"), 0.06f, 0.06f, 0.09f);
    }
    float beat = 0.5f + 0.5f * sinf(g_time * 13.823f); /* 132 BPM pulse */
    float em_scale = 3.1f + beat * g_music_intensity * 1.45f;
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uEmissiveScale"), em_scale);
    upload_pbr_lights();

    p_glActiveTexture(GL_TEXTURE0); glBindTexture(GL_TEXTURE_2D, g_tex_albedo);
    p_glActiveTexture(GL_TEXTURE1); glBindTexture(GL_TEXTURE_2D, g_tex_normal);
    p_glActiveTexture(GL_TEXTURE2); glBindTexture(GL_TEXTURE_2D, g_tex_orm);
    p_glActiveTexture(GL_TEXTURE3); glBindTexture(GL_TEXTURE_2D, g_tex_emissive);
    p_glActiveTexture(GL_TEXTURE4); glBindTexture(GL_TEXTURE_2D, g_tex_map);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uAlbedo"), 0);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uNormal"), 1);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uORM"), 2);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uEmissive"), 3);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uMapTex"), 4);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uRayTracing"), g_cfg.ray_tracing);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uMapW"), MAX_MAP);
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uMapH"), MAX_MAP);

    if (g_world_vao && g_world_cnt > 0) {
        p_glBindVertexArray(g_world_vao);
        glDrawArrays(GL_TRIANGLES, 0, g_world_cnt);
    }
}

void hal_draw_door(double x, double z, int orient_x, double open_amount) {
    hal_flush_world();
    float lift = (float)open_amount * 3.4f;
    Mat4 m = mat4_translate((float)x, 1.9f + lift, (float)z);
    if (orient_x) m = mat4_mul(m, mat4_scale(2.96f, 3.8f, 0.36f));
    else          m = mat4_mul(m, mat4_scale(0.36f, 3.8f, 2.96f));
    draw_solid_cube(m, 0.34f, 0.36f, 0.42f, 0.85f, 0.32f, 0.0f, 0.0f, 0.0f, 0.0f);
    /* Glowing locking bar */
    Mat4 bar = mat4_translate((float)x, 1.45f + lift, (float)z);
    if (orient_x) bar = mat4_mul(bar, mat4_scale(2.4f, 0.14f, 0.44f));
    else          bar = mat4_mul(bar, mat4_scale(0.44f, 0.14f, 2.4f));
    draw_solid_cube(bar, 1.0f, 0.6f, 0.15f, 0.2f, 0.2f, 1.0f, 0.42f, 0.06f, 0.0f);
}

void hal_draw_portal(double x, double z, double time_sec) {
    hal_flush_world();
    p_glUseProgram(g_prog_emit);
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uVP"), 1, GL_FALSE, g_vp.m);
    glEnable(GL_BLEND);
    glBlendFunc(GL_SRC_ALPHA, GL_ONE);
    glDepthMask(GL_FALSE);
    for (int i = 0; i < 3; i++) {
        float pulse = 1.0f + 0.08f * sinf((float)time_sec * 4.0f + i * 1.6f);
        float r = (i == 0) ? 0.1f : (i == 1 ? 0.3f : 0.9f);
        float g = (i == 0) ? 0.95f : (i == 1 ? 0.6f : 1.0f);
        float b = (i == 0) ? 1.0f : 1.0f;
        Mat4 m = mat4_mul(mat4_translate((float)x, 1.75f, (float)z),
                 mat4_mul(mat4_rot_z((float)time_sec * (i % 2 == 0 ? 1.2f : -1.8f)),
                 mat4_scale((1.65f - i * 0.42f) * pulse, (2.6f - i * 0.55f) * pulse, 0.14f)));
        p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uModel"), 1, GL_FALSE, m.m);
        p_glUniform4f(p_glGetUniformLocation(g_prog_emit, "uColor"), r * 2.4f, g * 2.4f, b * 2.6f, 0.55f);
        p_glBindVertexArray(g_sphere_vao);
        glDrawArrays(GL_TRIANGLES, 0, g_sphere_cnt);
    }
    glDepthMask(GL_TRUE);
    glDisable(GL_BLEND);
    p_glUseProgram(g_prog_pbr);
}

void hal_draw_enemy(int kind, double x, double y, double z, double yaw,
                    double anim_t, double hp_ratio, double hit_flash, double death_t) {
    (void)hp_ratio;
    hal_flush_world();
    float dt = (float)death_t;
    float fall = dt > 0.0f ? (dt > 1.0f ? 1.0f : dt) : 0.0f;
    float scale_y = 1.0f - fall * 0.72f;
    float base_y = (float)y;
    float sw = sinf((float)anim_t * 6.5f) * (1.0f - fall);
    float fl = (float)hit_flash;

    Mat4 root = mat4_mul(mat4_translate((float)x, base_y, (float)z),
                mat4_mul(mat4_rot_y((float)yaw),
                mat4_mul(mat4_rot_x(fall * 1.45f),
                mat4_scale(1.0f, scale_y, 1.0f))));

    if (kind == 2) {
        /* Cacodemon: Floating horned crimson orb with giant glowing eye */
        float bob = 1.95f + sinf((float)anim_t * 2.8f) * 0.25f * (1.0f - fall);
        Mat4 b = mat4_mul(mat4_translate((float)x, base_y + bob * scale_y, (float)z),
                 mat4_mul(mat4_rot_y((float)yaw),
                 mat4_scale(1.0f, 1.0f - fall * 0.5f, 1.0f)));
        draw_solid_sphere(mat4_mul(b, mat4_scale(1.35f, 1.25f, 1.25f)), 0.62f, 0.08f, 0.08f, 0.15f, 0.42f, 0.12f,0.01f,0.01f, fl);
        /* Giant glowing cyclops eye */
        draw_solid_sphere(mat4_mul(b, mat4_mul(mat4_translate(0, 0.16f, 0.54f), mat4_scale(0.42f, 0.36f, 0.24f))),
                          0.9f, 1.0f, 0.2f, 0.0f, 0.1f, 0.8f, 1.0f, 0.15f, fl);
        draw_solid_sphere(mat4_mul(b, mat4_mul(mat4_translate(0, 0.16f, 0.63f), mat4_scale(0.14f, 0.28f, 0.12f))),
                          0.02f, 0.02f, 0.02f, 0.0f, 0.1f, 0,0,0, fl);
        /* Gaping plasma maw */
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(0, -0.24f, 0.50f), mat4_scale(0.62f, 0.22f, 0.22f))),
                        0.08f, 0.1f, 0.08f, 0.0f, 0.5f, 0.15f, 0.9f, 0.65f, fl);
        /* Crown horns */
        for (int i = -2; i <= 2; i++) {
            float a = i * 0.42f;
            Mat4 h = mat4_mul(b, mat4_mul(mat4_translate(sinf(a)*0.48f, 0.62f, cosf(a)*0.1f - 0.1f),
                     mat4_mul(mat4_rot_z(-a * 0.8f), mat4_scale(0.14f, 0.42f, 0.14f))));
            draw_solid_cube(h, 0.78f, 0.72f, 0.56f, 0.1f, 0.5f, 0,0,0, fl);
        }
        return;
    }

    if (kind == 4) {
        /* Pinky Bull-Demon: Wide hunched magenta-crimson armored charger */
        float chg = sinf((float)anim_t * 14.0f) * (1.0f - fall);
        Mat4 b = mat4_mul(mat4_translate((float)x, base_y, (float)z),
                 mat4_mul(mat4_rot_y((float)yaw),
                 mat4_mul(mat4_rot_x(0.28f + fall * 1.25f), mat4_scale(1.22f, scale_y * 0.92f, 1.38f))));
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(-0.36f, 0.36f, chg * 0.22f), mat4_scale(0.34f, 0.72f, 0.36f))), 0.58f,0.12f,0.28f, 0.25f,0.48f, 0,0,0, fl);
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate( 0.36f, 0.36f,-chg * 0.22f), mat4_scale(0.34f, 0.72f, 0.36f))), 0.58f,0.12f,0.28f, 0.25f,0.48f, 0,0,0, fl);
        draw_solid_sphere(mat4_mul(b, mat4_mul(mat4_translate(0, 0.98f, 0.0f), mat4_scale(1.18f, 0.88f, 1.08f))), 0.72f,0.14f,0.34f, 0.30f,0.38f, 0.12f,0.01f,0.04f, fl);
        /* Armored bull-plate & forward battering horns */
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(0, 1.12f, 0.42f), mat4_scale(0.92f, 0.52f, 0.52f))), 0.28f,0.22f,0.26f, 0.82f,0.30f, 0,0,0, fl);
        draw_solid_sphere(mat4_mul(b, mat4_mul(mat4_translate(-0.24f, 1.18f, 0.68f), mat4_scale(0.14f, 0.10f, 0.10f))), 1,1,0.2f, 0,0.1f, 1.0f,0.85f,0.10f, fl);
        draw_solid_sphere(mat4_mul(b, mat4_mul(mat4_translate( 0.24f, 1.18f, 0.68f), mat4_scale(0.14f, 0.10f, 0.10f))), 1,1,0.2f, 0,0.1f, 1.0f,0.85f,0.10f, fl);
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(-0.48f, 1.24f, 0.68f), mat4_mul(mat4_rot_x(1.05f), mat4_scale(0.14f, 0.52f, 0.14f)))), 0.90f,0.84f,0.72f, 0.2f,0.35f, 0,0,0, fl);
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate( 0.48f, 1.24f, 0.68f), mat4_mul(mat4_rot_x(1.05f), mat4_scale(0.14f, 0.52f, 0.14f)))), 0.90f,0.84f,0.72f, 0.2f,0.35f, 0,0,0, fl);
        return;
    }

    if (kind == 5) {
        /* Rail-Sniper Acolyte: Tall hooded obsidian cyber-cultist + long rail-rifle */
        Mat4 b = root;
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(0, 0.72f, 0), mat4_scale(0.66f, 1.44f, 0.48f))), 0.10f,0.10f,0.14f, 0.55f,0.52f, 0,0,0, fl);
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(0, 1.48f, 0.0f), mat4_scale(0.84f, 0.70f, 0.54f))), 0.14f,0.14f,0.18f, 0.78f,0.34f, 0,0,0, fl);
        /* Hooded skull + glowing crimson laser visor */
        draw_solid_sphere(mat4_mul(b, mat4_mul(mat4_translate(0, 2.08f, 0.04f), mat4_scale(0.56f, 0.64f, 0.56f))), 0.08f,0.08f,0.12f, 0.35f,0.55f, 0,0,0, fl);
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(0, 2.06f, 0.29f), mat4_scale(0.36f, 0.10f, 0.10f))), 1,0.1f,0.1f, 0,0.1f, 2.2f,0.14f,0.10f, fl);
        /* Long glowing rail-sniper barrel */
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(0.42f, 1.46f, 0.55f), mat4_scale(0.14f, 0.16f, 1.45f))), 0.26f,0.28f,0.34f, 0.94f,0.20f, 0,0,0, fl);
        draw_solid_cube(mat4_mul(b, mat4_mul(mat4_translate(0.42f, 1.46f, 0.78f), mat4_scale(0.06f, 0.06f, 1.15f))), 1,0.1f,0.1f, 0,0.1f, 1.9f,0.18f,0.12f, fl);
        return;
    }

    if (kind == 6) {
        /* Hell-Sentinel Drone: Hovering armored plasma-ring turret */
        float bob = 1.90f + sinf((float)anim_t * 4.5f) * 0.20f * (1.0f - fall);
        Mat4 b = mat4_mul(mat4_translate((float)x, base_y + bob * scale_y, (float)z),
                 mat4_mul(mat4_rot_y((float)yaw), mat4_scale(1.0f, 1.0f - fall * 0.5f, 1.0f)));
        draw_solid_sphere(mat4_mul(b, mat4_scale(0.82f, 0.82f, 0.82f)), 0.18f,0.20f,0.26f, 0.92f,0.22f, 0,0,0, fl);
        draw_solid_sphere(mat4_mul(b, mat4_mul(mat4_translate(0, 0.0f, 0.36f), mat4_scale(0.32f, 0.32f, 0.24f))), 0.2f,1.0f,0.5f, 0,0.1f, 0.22f,1.8f,0.85f, fl);
        Mat4 spin = mat4_mul(b, mat4_rot_z((float)anim_t * 3.8f));
        for (int i = 0; i < 4; i++) {
            float a = (float)i * 1.5708f;
            draw_solid_cube(mat4_mul(spin, mat4_mul(mat4_translate(cosf(a)*0.68f, sinf(a)*0.68f, 0.0f),
                            mat4_mul(mat4_rot_z(a), mat4_scale(0.32f, 0.12f, 0.28f)))), 0.72f,0.26f,0.14f, 0.86f,0.26f, 0.8f,0.22f,0.08f, fl);
        }
        return;
    }

    float sz = (kind == 3) ? 1.48f : ((kind == 1) ? 1.18f : 0.92f);
    float cr = (kind == 3) ? 0.34f : ((kind == 1) ? 0.40f : 0.56f);
    float cg = (kind == 3) ? 0.16f : ((kind == 1) ? 0.22f : 0.18f);
    float cb = (kind == 3) ? 0.16f : ((kind == 1) ? 0.18f : 0.12f);
    float er = (kind == 3) ? 1.0f  : ((kind == 1) ? 0.95f : 1.0f);
    float eg = (kind == 3) ? 0.26f : ((kind == 1) ? 0.18f : 0.55f);
    float eb = (kind == 3) ? 0.06f : ((kind == 1) ? 0.08f : 0.08f);
    root = mat4_mul(root, mat4_scale(sz, sz, sz));

    /* Muscular Armored Legs + Knee Guards */
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(-0.23f, 0.44f, sw * 0.14f), mat4_scale(0.28f, 0.88f, 0.30f))), cr*0.82f,cg*0.78f,cb*0.78f, 0.32f,0.52f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate( 0.23f, 0.44f,-sw * 0.14f), mat4_scale(0.28f, 0.88f, 0.30f))), cr*0.82f,cg*0.78f,cb*0.78f, 0.32f,0.52f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(-0.23f, 0.42f, 0.17f + sw * 0.14f), mat4_scale(0.22f, 0.22f, 0.12f))), 0.24f,0.24f,0.28f, 0.88f,0.28f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate( 0.23f, 0.42f, 0.17f - sw * 0.14f), mat4_scale(0.22f, 0.22f, 0.12f))), 0.24f,0.24f,0.28f, 0.88f,0.28f, 0,0,0, fl);
    /* Waist + Sculpted Armored Torso + Glowing Rib Vents */
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(0, 0.90f, 0), mat4_scale(0.62f, 0.26f, 0.40f))), 0.18f,0.17f,0.20f, 0.72f,0.42f, 0,0,0, fl);
    draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate(0, 1.32f, 0), mat4_scale(0.96f, 0.96f, 0.64f))), cr,cg,cb, (kind>=1)?0.42f:0.15f, 0.40f, 0,0,0, fl);
    /* Beveled Cyber Chestplate */
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(0, 1.36f, 0.18f), mat4_scale(0.76f, 0.56f, 0.26f))), 0.20f,0.21f,0.25f, 0.88f,0.28f, 0,0,0, fl);
    /* Glowing Furnace Core & Chest Vents */
    draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate(0, 1.36f, 0.30f), mat4_scale(0.28f, 0.28f, 0.14f))),
                      1,0.5f,0.1f, 0.0f, 0.1f, er, eg, eb, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(-0.24f, 1.24f, 0.31f), mat4_mul(mat4_rot_z(0.35f), mat4_scale(0.18f, 0.045f, 0.06f)))), 1,1,1, 0,0.1f, er*0.8f,eg*0.8f,eb*0.8f, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate( 0.24f, 1.24f, 0.31f), mat4_mul(mat4_rot_z(-0.35f), mat4_scale(0.18f, 0.045f, 0.06f)))), 1,1,1, 0,0.1f, er*0.8f,eg*0.8f,eb*0.8f, fl);
    /* Sculpted Shoulder Pauldrons with Spikes */
    draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate(-0.56f, 1.56f, 0), mat4_scale(0.46f, 0.40f, 0.48f))), 0.22f,0.22f,0.26f, 0.90f,0.26f, 0,0,0, fl);
    draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate( 0.56f, 1.56f, 0), mat4_scale(0.46f, 0.40f, 0.48f))), 0.22f,0.22f,0.26f, 0.90f,0.26f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(-0.68f, 1.80f, 0), mat4_mul(mat4_rot_z(0.45f), mat4_scale(0.10f, 0.30f, 0.10f)))), 0.72f,0.62f,0.46f, 0.25f,0.45f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate( 0.68f, 1.80f, 0), mat4_mul(mat4_rot_z(-0.45f), mat4_scale(0.10f, 0.30f, 0.10f)))), 0.72f,0.62f,0.46f, 0.25f,0.45f, 0,0,0, fl);
    /* Articulated Arms + Glowing Claws */
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(-0.64f, 1.12f, -sw * 0.22f), mat4_mul(mat4_rot_x(sw * 0.35f), mat4_scale(0.24f, 0.74f, 0.24f)))), cr,cg,cb, 0.35f,0.48f, 0,0,0, fl);
    draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate(-0.64f, 0.74f, -sw * 0.22f + 0.08f), mat4_scale(0.26f, 0.24f, 0.28f))), 1,0.5f,0.1f, 0.2f,0.3f, er*0.45f,eg*0.45f,eb*0.45f, fl);
    if (kind == 3) {
        /* Cyber-Baron heavy glowing arm cannon */
        draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(0.68f, 1.18f, 0.28f), mat4_scale(0.28f, 0.30f, 0.96f))), 0.25f,0.27f,0.30f, 0.94f,0.22f, 0.0f,0.0f,0.0f, fl);
        draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate(0.68f, 1.18f, 0.76f), mat4_scale(0.24f, 0.24f, 0.24f))), 1,0.5f,0.1f, 0,0.1f, 1.0f,0.28f,0.05f, fl);
    } else {
        draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate( 0.64f, 1.12f, sw * 0.22f), mat4_mul(mat4_rot_x(-sw * 0.35f), mat4_scale(0.24f, 0.74f, 0.24f)))), cr,cg,cb, 0.35f,0.48f, 0,0,0, fl);
        draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate( 0.64f, 0.74f, sw * 0.22f + 0.08f), mat4_scale(0.26f, 0.24f, 0.28f))), 1,0.5f,0.1f, 0.2f,0.3f, er*0.45f,eg*0.45f,eb*0.45f, fl);
    }
    /* Sculpted Demon Skull Head + Glowing Eyes + Curved Horns */
    draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate(0, 1.98f, 0.08f), mat4_scale(0.50f, 0.52f, 0.52f))), cr*0.95f,cg*0.88f,cb*0.88f, 0.22f,0.42f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(0, 1.84f, 0.22f), mat4_scale(0.32f, 0.14f, 0.24f))), 0.14f,0.10f,0.10f, 0.2f,0.5f, er*0.35f,eg*0.18f,eb*0.05f, fl);
    draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate(-0.11f, 2.02f, 0.29f), mat4_scale(0.11f, 0.08f, 0.08f))), 1,1,1, 0,0.1f, er*1.6f, eg*1.6f, eb*1.6f, fl);
    draw_solid_sphere(mat4_mul(root, mat4_mul(mat4_translate( 0.11f, 2.02f, 0.29f), mat4_scale(0.11f, 0.08f, 0.08f))), 1,1,1, 0,0.1f, er*1.6f, eg*1.6f, eb*1.6f, fl);
    /* Two-segment curved horns */
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(-0.26f, 2.24f, 0.02f), mat4_mul(mat4_rot_z(0.60f), mat4_scale(0.11f, 0.28f, 0.11f)))), 0.72f,0.65f,0.50f, 0.15f,0.48f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate(-0.34f, 2.46f, 0.10f), mat4_mul(mat4_rot_x(0.45f), mat4_mul(mat4_rot_z(-0.25f), mat4_scale(0.075f, 0.28f, 0.075f))))), 0.85f,0.78f,0.62f, 0.15f,0.42f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate( 0.26f, 2.24f, 0.02f), mat4_mul(mat4_rot_z(-0.60f), mat4_scale(0.11f, 0.28f, 0.11f)))), 0.72f,0.65f,0.50f, 0.15f,0.48f, 0,0,0, fl);
    draw_solid_cube(mat4_mul(root, mat4_mul(mat4_translate( 0.34f, 2.46f, 0.10f), mat4_mul(mat4_rot_x(0.45f), mat4_mul(mat4_rot_z(0.25f), mat4_scale(0.075f, 0.28f, 0.075f))))), 0.85f,0.78f,0.62f, 0.15f,0.42f, 0,0,0, fl);
}

void hal_draw_projectile(int kind, double x, double y, double z, double scale) {
    hal_flush_world();
    p_glUseProgram(g_prog_emit);
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uVP"), 1, GL_FALSE, g_vp.m);
    float s = (float)scale;
    float r = 0.2f, g = 0.9f, b = 1.0f;
    if (kind == 1) { r = 1.0f; g = 0.38f; b = 0.08f; }      /* enemy fireball */
    else if (kind == 2) { r = 0.25f; g = 1.0f; b = 0.35f; } /* BFG emerald orb */
    else if (kind == 3) { r = 1.0f; g = 0.15f; b = 0.65f; } /* boss plasma */
    else if (kind == 4) { r = 1.0f; g = 0.62f; b = 0.14f; } /* hellforge rocket */
    else if (kind == 5) { r = 1.0f; g = 0.32f; b = 0.05f; } /* incendiary slug */

    /* Bright core */
    Mat4 m = mat4_mul(mat4_translate((float)x, (float)y, (float)z), mat4_scale(s, s, s));
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uModel"), 1, GL_FALSE, m.m);
    p_glUniform4f(p_glGetUniformLocation(g_prog_emit, "uColor"), r * 4.2f, g * 4.2f, b * 4.2f, 1.0f);
    p_glBindVertexArray(g_sphere_vao);
    glDrawArrays(GL_TRIANGLES, 0, g_sphere_cnt);
    /* Outer glow shell */
    glEnable(GL_BLEND); glBlendFunc(GL_SRC_ALPHA, GL_ONE); glDepthMask(GL_FALSE);
    Mat4 m2 = mat4_mul(mat4_translate((float)x, (float)y, (float)z), mat4_scale(s * 2.1f, s * 2.1f, s * 2.1f));
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uModel"), 1, GL_FALSE, m2.m);
    p_glUniform4f(p_glGetUniformLocation(g_prog_emit, "uColor"), r * 1.8f, g * 1.8f, b * 1.8f, 0.45f);
    glDrawArrays(GL_TRIANGLES, 0, g_sphere_cnt);
    glDepthMask(GL_TRUE); glDisable(GL_BLEND);
    p_glUseProgram(g_prog_pbr);
}

void hal_draw_particle(double x, double y, double z, double r, double g, double b, double size) {
    hal_flush_world();
    p_glUseProgram(g_prog_emit);
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uVP"), 1, GL_FALSE, g_vp.m);
    float s = (float)size;
    Mat4 m = mat4_mul(mat4_translate((float)x, (float)y, (float)z), mat4_scale(s, s, s));
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uModel"), 1, GL_FALSE, m.m);
    p_glUniform4f(p_glGetUniformLocation(g_prog_emit, "uColor"), (float)r * 3.0f, (float)g * 3.0f, (float)b * 3.0f, 1.0f);
    p_glBindVertexArray(g_cube_vao);
    glDrawArrays(GL_TRIANGLES, 0, g_cube_cnt);
    p_glUseProgram(g_prog_pbr);
}

void hal_draw_decal(int kind, double x, double y, double z, double r, double g, double b, double size) {
    hal_flush_world();
    float s = (float)size;
    if (kind == 0) {
        /* Persistent brass shell casing */
        Mat4 m = mat4_mul(mat4_translate((float)x, (float)y, (float)z),
                 mat4_mul(mat4_rot_y((float)(x * 7.3 + z * 5.1)), mat4_scale(s * 0.65f, s * 0.55f, s * 1.65f)));
        draw_solid_cube(m, 0.92f, 0.74f, 0.24f, 0.96f, 0.22f, 0.15f, 0.10f, 0.02f, 0.0f);
    } else if (kind == 1) {
        /* Charred scorch crater with faint glowing ember core */
        Mat4 m = mat4_mul(mat4_translate((float)x, 0.025f, (float)z), mat4_scale(s, 0.03f, s));
        draw_solid_sphere(m, 0.05f, 0.04f, 0.04f, 0.05f, 0.95f, (float)r * 0.45f, (float)g * 0.22f, (float)b * 0.08f, 0.0f);
    } else {
        /* Chunky 3D wet gore gib */
        Mat4 m = mat4_mul(mat4_translate((float)x, (float)y, (float)z),
                 mat4_mul(mat4_rot_y((float)(x * 4.7 + z * 9.3)), mat4_scale(s * 1.1f, s * 0.72f, s * 1.3f)));
        draw_solid_cube(m, (float)r, (float)g, (float)b, 0.05f, 0.24f, (float)r * 0.25f, 0.02f, 0.02f, 0.0f);
    }
}

void hal_draw_pickup(int kind, double x, double y, double z, double bob_t) {
    hal_flush_world();
    if (kind == 7) {
        /* Explosive Hazard Barrel (bob_t carries hp_ratio 0..1) */
        float hpr = (float)bob_t; if (hpr < 0.0f) hpr = 0.0f; if (hpr > 1.0f) hpr = 1.0f;
        float dmg_flick = (hpr < 0.99f) ? (0.5f + 0.5f * sinf(g_time * 28.0f)) : 0.0f;
        Mat4 bm = mat4_translate((float)x, (float)y + 0.62f, (float)z);
        draw_solid_sphere(mat4_mul(bm, mat4_scale(0.86f, 1.24f, 0.86f)), 0.28f,0.30f,0.32f, 0.72f,0.42f, dmg_flick * 0.85f, dmg_flick * 0.22f, 0.0f, 0.0f);
        draw_solid_cube(mat4_mul(bm, mat4_mul(mat4_translate(0, 0.10f, 0), mat4_scale(0.76f, 0.24f, 0.76f))), 0.95f,0.78f,0.08f, 0.2f,0.45f, 0.25f,0.18f,0.0f, 0.0f);
        draw_solid_sphere(mat4_mul(bm, mat4_mul(mat4_translate(0, 0.60f, 0), mat4_scale(0.68f, 0.12f, 0.68f))), 0.2f,0.95f,0.2f, 0.1f,0.2f, 0.22f + dmg_flick * 1.4f, 1.25f - dmg_flick * 0.6f, 0.18f, 0.0f);
        return;
    }
    float py = (float)y + 0.65f + sinf((float)bob_t * 3.2f) * 0.14f;
    Mat4 m = mat4_mul(mat4_translate((float)x, py, (float)z), mat4_rot_y((float)bob_t * 2.0f));
    if (kind == 0) {
        /* Medkit */
        draw_solid_cube(mat4_mul(m, mat4_scale(0.58f, 0.42f, 0.36f)), 0.85f,0.88f,0.92f, 0.2f,0.3f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(m, mat4_scale(0.32f, 0.10f, 0.40f)), 0.1f,1,0.3f, 0,0.2f, 0.15f,1.0f,0.35f, 0);
        draw_solid_cube(mat4_mul(m, mat4_scale(0.10f, 0.30f, 0.40f)), 0.1f,1,0.3f, 0,0.2f, 0.15f,1.0f,0.35f, 0);
    } else if (kind == 1) {
        /* Armor Shard */
        draw_solid_cube(mat4_mul(m, mat4_mul(mat4_rot_x(0.5f), mat4_scale(0.40f, 0.56f, 0.40f))), 0.15f,0.65f,0.95f, 0.9f,0.2f, 0.1f,0.65f,1.0f, 0);
    } else if (kind == 3 || kind == 4 || kind == 5) {
        /* Classic Doom Keycard (3=RED, 4=BLUE, 5=YELLOW) */
        float kr = (kind == 3) ? 1.0f : (kind == 5 ? 1.0f : 0.15f);
        float kg = (kind == 3) ? 0.14f : (kind == 5 ? 0.88f : 0.58f);
        float kb = (kind == 3) ? 0.12f : (kind == 5 ? 0.10f : 1.0f);
        draw_solid_cube(mat4_mul(m, mat4_scale(0.58f, 0.36f, 0.08f)), kr, kg, kb, 0.85f, 0.22f, kr * 1.4f, kg * 1.4f, kb * 1.4f, 0);
        draw_solid_cube(mat4_mul(m, mat4_mul(mat4_translate(-0.14f, 0.06f, 0.05f), mat4_scale(0.18f, 0.12f, 0.03f))), 0.95f, 0.92f, 0.72f, 0.95f, 0.18f, 0.4f, 0.38f, 0.2f, 0);
    } else if (kind == 6) {
        /* Berserk Overdrive Orb */
        float pulse = 1.0f + sinf((float)bob_t * 8.0f) * 0.14f;
        draw_solid_sphere(mat4_mul(m, mat4_scale(0.56f * pulse, 0.56f * pulse, 0.56f * pulse)), 1.0f, 0.14f, 0.18f, 0.15f, 0.18f, 2.0f, 0.18f, 0.22f, 0);
        Mat4 ring = mat4_mul(m, mat4_rot_z((float)bob_t * 4.5f));
        draw_solid_cube(mat4_mul(ring, mat4_scale(0.82f, 0.07f, 0.07f)), 1.0f, 0.85f, 0.25f, 0.9f, 0.2f, 1.5f, 0.75f, 0.12f, 0);
    } else {
        /* Ammo Energy Cell */
        draw_solid_cube(mat4_mul(m, mat4_scale(0.52f, 0.36f, 0.42f)), 0.30f,0.32f,0.36f, 0.85f,0.35f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(m, mat4_scale(0.36f, 0.42f, 0.22f)), 1,0.75f,0.1f, 0.2f,0.2f, 1.0f,0.70f,0.10f, 0);
    }
}

void hal_draw_light_shaft(double x, double z, double r, double g, double b, double radius, double alpha) {
    hal_flush_world();
    p_glUseProgram(g_prog_emit);
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uVP"), 1, GL_FALSE, g_vp.m);
    glEnable(GL_BLEND); glBlendFunc(GL_SRC_ALPHA, GL_ONE); glDepthMask(GL_FALSE);
    for (int i = 0; i < 3; i++) {
        float sc = (float)radius * (0.55f + (float)i * 0.38f);
        float a = (float)alpha * (0.42f - (float)i * 0.11f);
        Mat4 m = mat4_mul(mat4_translate((float)x, 2.05f, (float)z),
                 mat4_scale(sc, 4.4f, sc));
        p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uModel"), 1, GL_FALSE, m.m);
        p_glUniform4f(p_glGetUniformLocation(g_prog_emit, "uColor"), (float)r * 1.25f, (float)g * 1.25f, (float)b * 1.25f, a);
        p_glBindVertexArray(g_sphere_vao);
        glDrawArrays(GL_TRIANGLES, 0, g_sphere_cnt);
    }
    glDepthMask(GL_TRUE); glDisable(GL_BLEND);
    p_glUseProgram(g_prog_pbr);
}

void hal_draw_lightning(double x0, double y0, double z0, double x1, double y1, double z1, double r, double g, double b) {
    hal_flush_world();
    p_glUseProgram(g_prog_emit);
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uVP"), 1, GL_FALSE, g_vp.m);
    glEnable(GL_BLEND); glBlendFunc(GL_SRC_ALPHA, GL_ONE); glDepthMask(GL_FALSE);
    int segs = 24;
    for (int i = 0; i < segs; i++) {
        float t = ((float)i + 0.5f) / (float)segs;
        float px = (float)x0 + ((float)x1 - (float)x0) * t;
        float py = (float)y0 + ((float)y1 - (float)y0) * t;
        float pz = (float)z0 + ((float)z1 - (float)z0) * t;
        float env = sinf(t * (float)M_PI);
        float jx = sinf(g_time * 37.0f + i * 2.1f + (float)x1) * 0.22f * env;
        float jy = cosf(g_time * 41.0f + i * 2.7f + (float)z1) * 0.20f * env;
        float jz = sinf(g_time * 29.0f + i * 1.5f) * 0.22f * env;
        Mat4 m = mat4_mul(mat4_translate(px + jx, py + jy, pz + jz), mat4_scale(0.18f, 0.14f, 0.18f));
        p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uModel"), 1, GL_FALSE, m.m);
        p_glUniform4f(p_glGetUniformLocation(g_prog_emit, "uColor"), (float)r * 4.5f, (float)g * 4.5f, (float)b * 4.5f, 0.85f);
        p_glBindVertexArray(g_sphere_vao);
        glDrawArrays(GL_TRIANGLES, 0, g_sphere_cnt);
    }
    glDepthMask(GL_TRUE); glDisable(GL_BLEND);
    p_glUseProgram(g_prog_pbr);
}

/* 3D First-Person PBR Weapon Viewmodel (5 Weapons!) */
void hal_draw_weapon(int weapon_id, double recoil, double sway_x, double sway_y, double muzzle_flash, double charge) {
    hal_flush_world();
    glClear(GL_DEPTH_BUFFER_BIT);
    p_glUseProgram(g_prog_pbr);

    float aspect = (float)g_win_w / (float)(g_win_h > 0 ? g_win_h : 1);
    Mat4 wproj = mat4_perspective(64.0f * (float)M_PI / 180.0f, aspect, 0.02f, 10.0f);
    p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_pbr, "uVP"), 1, GL_FALSE, wproj.m);
    p_glUniform3f(p_glGetUniformLocation(g_prog_pbr, "uCamPos"), 0, 0, 0);
    p_glUniform1f(p_glGetUniformLocation(g_prog_pbr, "uFogDensity"), 0.0f);

    float prev_lpos[8] = { -0.6f, 0.8f, 0.3f, 5.0f,  0.6f, -0.2f, -0.8f, 6.0f };
    float mr = 1.0f, mg = 0.65f, mb = 0.2f;
    if (weapon_id == 1) { mr = 1.0f; mg = 0.78f; mb = 0.28f; }
    else if (weapon_id == 2) { mr = 0.18f; mg = 0.92f; mb = 1.0f; }
    else if (weapon_id == 3) { mr = 1.0f; mg = 0.48f; mb = 0.12f; }
    if (weapon_id == 4) { mr = 0.25f; mg = 1.0f; mb = 0.40f; }
    else if (weapon_id == 5) { mr = 1.0f; mg = 0.42f; mb = 0.08f; }
    float prev_lcol[8] = { 0.85f,0.92f,1.0f,3.4f,  mr,mg,mb, 2.2f + (float)muzzle_flash * 14.0f };
    p_glUniform1i(p_glGetUniformLocation(g_prog_pbr, "uNumLights"), 2);
    p_glUniform4fv(p_glGetUniformLocation(g_prog_pbr, "uLightPos"), 2, prev_lpos);
    p_glUniform4fv(p_glGetUniformLocation(g_prog_pbr, "uLightCol"), 2, prev_lcol);

    float rec = (float)recoil;
    float sx = (float)sway_x;
    float sy = (float)sway_y;
    Mat4 base = mat4_mul(mat4_translate(0.28f + sx, -0.27f + sy - rec * 0.04f, -0.58f + rec * 0.18f),
                mat4_rot_x(rec * 0.20f));

    if (weapon_id == 0) {
        /* Super Combat Shotgun */
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, -0.02f, 0.08f), mat4_scale(0.115f, 0.12f, 0.44f))), 0.18f,0.19f,0.22f, 0.88f,0.34f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(-0.028f, 0.04f, -0.18f), mat4_scale(0.042f, 0.042f, 0.56f))), 0.36f,0.38f,0.42f, 0.95f,0.22f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate( 0.028f, 0.04f, -0.18f), mat4_scale(0.042f, 0.042f, 0.56f))), 0.36f,0.38f,0.42f, 0.95f,0.22f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, -0.03f, -0.16f), mat4_scale(0.085f, 0.07f, 0.24f))), 0.14f,0.14f,0.16f, 0.35f,0.72f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, 0.072f, -0.06f), mat4_scale(0.030f, 0.024f, 0.08f))), 0.1f,1,0.3f, 0.1f,0.2f, 0.1f,1.0f,0.35f, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(-0.064f, 0.01f, 0.02f), mat4_scale(0.024f, 0.055f, 0.16f))), 0.85f,0.18f,0.12f, 0.3f,0.4f, 0,0,0, 0);
    } else if (weapon_id == 1) {
        /* Rotary Chaingun (4 spinning barrels!) */
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, -0.02f, 0.06f), mat4_scale(0.18f, 0.16f, 0.42f))), 0.22f,0.23f,0.26f, 0.90f,0.30f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(-0.11f, -0.01f, 0.04f), mat4_scale(0.06f, 0.12f, 0.20f))), 0.78f,0.58f,0.16f, 0.92f,0.26f, 0,0,0, 0);
        Mat4 spin = mat4_mul(base, mat4_mul(mat4_translate(0, 0.02f, -0.20f), mat4_rot_z((float)charge)));
        for (int b = 0; b < 4; b++) {
            float a = (float)b * 1.5708f;
            draw_solid_cube(mat4_mul(spin, mat4_mul(mat4_translate(cosf(a)*0.042f, sinf(a)*0.042f, 0.0f), mat4_scale(0.028f, 0.028f, 0.56f))),
                            0.42f,0.44f,0.48f, 0.96f,0.20f, 0,0,0, 0);
        }
        draw_solid_sphere(mat4_mul(base, mat4_mul(mat4_translate(0, 0.02f, -0.34f), mat4_scale(0.125f, 0.125f, 0.045f))),
                          0.2f,0.2f,0.2f, 0.8f,0.3f, 0.95f * (float)muzzle_flash, 0.35f * (float)muzzle_flash, 0.05f, 0);
    } else if (weapon_id == 2) {
        /* Heavy Plasma Rifle */
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, -0.01f, 0.02f), mat4_scale(0.14f, 0.14f, 0.52f))), 0.24f,0.28f,0.34f, 0.88f,0.28f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(-0.075f, 0.02f, -0.14f), mat4_scale(0.035f, 0.08f, 0.38f))), 0.18f,0.22f,0.28f, 0.9f,0.25f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate( 0.075f, 0.02f, -0.14f), mat4_scale(0.035f, 0.08f, 0.38f))), 0.18f,0.22f,0.28f, 0.9f,0.25f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, 0.025f, -0.18f), mat4_scale(0.055f, 0.055f, 0.42f))), 0.1f,0.9f,1.0f, 0.1f,0.1f, 0.15f,0.92f,1.0f, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, 0.082f, -0.04f), mat4_scale(0.06f, 0.018f, 0.18f))), 0.2f,1,1, 0,0.1f, 0.1f,0.85f,1.0f, 0);
    } else if (weapon_id == 3) {
        /* Hellforge Rocket Launcher */
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, 0.01f, 0.02f), mat4_scale(0.18f, 0.18f, 0.62f))), 0.20f,0.21f,0.24f, 0.86f,0.34f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, 0.01f, -0.26f), mat4_scale(0.21f, 0.21f, 0.12f))), 0.62f,0.42f,0.18f, 0.90f,0.28f, 0,0,0, 0);
        draw_solid_sphere(mat4_mul(base, mat4_mul(mat4_translate(0, 0.01f, -0.32f), mat4_scale(0.11f, 0.11f, 0.14f))), 0.95f,0.28f,0.08f, 0.2f,0.3f, 0.95f,0.38f,0.06f, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, 0.12f, -0.04f), mat4_scale(0.06f, 0.055f, 0.16f))), 0.18f,0.18f,0.22f, 0.85f,0.3f, 0.95f,0.58f,0.08f, 0);
    } else if (weapon_id == 4) {
        /* Hellforge BFG-9000 */
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(0, -0.01f, 0.04f), mat4_scale(0.21f, 0.19f, 0.48f))), 0.16f,0.16f,0.18f, 0.92f,0.28f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate(-0.09f, 0.02f, -0.22f), mat4_scale(0.055f, 0.105f, 0.58f))), 0.72f,0.52f,0.22f, 0.94f,0.24f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(base, mat4_mul(mat4_translate( 0.09f, 0.02f, -0.22f), mat4_scale(0.055f, 0.105f, 0.58f))), 0.72f,0.52f,0.22f, 0.94f,0.24f, 0,0,0, 0);
        float c = 0.072f + (float)charge * 0.024f;
        draw_solid_sphere(mat4_mul(base, mat4_mul(mat4_translate(0, 0.025f, -0.24f), mat4_scale(c, c, c * 1.4f))),
                          0.2f,1.0f,0.3f, 0,0.1f, 0.25f,1.0f,0.38f, 0);
        Mat4 ring = mat4_mul(base, mat4_mul(mat4_translate(0, 0.025f, -0.24f), mat4_rot_z(g_time * 4.5f)));
        draw_solid_cube(mat4_mul(ring, mat4_scale(0.16f, 0.014f, 0.02f)), 0.4f,1,0.5f, 0,0.1f, 0.3f,1.0f,0.45f, 0);
        draw_solid_cube(mat4_mul(ring, mat4_scale(0.014f, 0.16f, 0.02f)), 0.4f,1,0.5f, 0,0.1f, 0.3f,1.0f,0.45f, 0);
    } else {
        /* FEF9-BLADE / Chainsaw with animated spinning plasma teeth */
        float rev = sinf(g_time * 60.0f) * (0.008f + (float)muzzle_flash * 0.018f);
        Mat4 cb = mat4_mul(base, mat4_translate(-0.04f + rev, 0.01f + rev * 0.5f, 0.02f));
        draw_solid_cube(mat4_mul(cb, mat4_mul(mat4_translate(0, -0.02f, 0.12f), mat4_scale(0.18f, 0.17f, 0.32f))), 0.92f,0.28f,0.08f, 0.65f,0.36f, 0,0,0, 0);
        draw_solid_cube(mat4_mul(cb, mat4_mul(mat4_translate(-0.01f, 0.09f, 0.08f), mat4_scale(0.20f, 0.028f, 0.04f))), 0.18f,0.18f,0.22f, 0.9f,0.25f, 0,0,0, 0);
        /* Titanium blade guide bar */
        draw_solid_cube(mat4_mul(cb, mat4_mul(mat4_translate(0, 0.01f, -0.26f), mat4_scale(0.028f, 0.11f, 0.60f))), 0.46f,0.48f,0.54f, 0.96f,0.20f, 0,0,0, 0);
        /* Animated plasma-orange teeth racing along blade edges */
        for (int t = 0; t < 7; t++) {
            float tz = -0.02f - fmodf((float)t * 0.082f + g_time * 0.85f, 0.54f);
            draw_solid_cube(mat4_mul(cb, mat4_mul(mat4_translate(0, 0.072f, tz), mat4_scale(0.036f, 0.022f, 0.032f))), 1.0f,0.65f,0.15f, 0.9f,0.2f, 1.8f,0.62f,0.08f, 0);
            draw_solid_cube(mat4_mul(cb, mat4_mul(mat4_translate(0, -0.052f, tz), mat4_scale(0.036f, 0.022f, 0.032f))), 1.0f,0.65f,0.15f, 0.9f,0.2f, 1.8f,0.62f,0.08f, 0);
        }
    }

    /* Star-Burst Muzzle Flash */
    if (muzzle_flash > 0.02) {
        p_glUseProgram(g_prog_emit);
        p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uVP"), 1, GL_FALSE, wproj.m);
        glEnable(GL_BLEND); glBlendFunc(GL_SRC_ALPHA, GL_ONE); glDepthMask(GL_FALSE);
        float mf = (float)muzzle_flash;
        for (int s = 0; s < 3; s++) {
            float rot = g_time * 31.0f + s * 1.0472f;
            Mat4 fm = mat4_mul(base, mat4_mul(mat4_translate(0, 0.03f, -0.52f),
                      mat4_mul(mat4_rot_z(rot), mat4_scale(0.32f * mf, 0.085f * mf, 0.26f * mf))));
            p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uModel"), 1, GL_FALSE, fm.m);
            p_glUniform4f(p_glGetUniformLocation(g_prog_emit, "uColor"), mr * 4.5f, mg * 4.5f, mb * 4.5f, mf * 0.88f);
            p_glBindVertexArray(g_sphere_vao);
            glDrawArrays(GL_TRIANGLES, 0, g_sphere_cnt);
        }
        Mat4 core = mat4_mul(base, mat4_mul(mat4_translate(0, 0.03f, -0.50f),
                    mat4_scale(0.11f * mf, 0.11f * mf, 0.14f * mf)));
        p_glUniformMatrix4fv(p_glGetUniformLocation(g_prog_emit, "uModel"), 1, GL_FALSE, core.m);
        p_glUniform4f(p_glGetUniformLocation(g_prog_emit, "uColor"), 5.5f, 5.5f, 5.2f, mf);
        glDrawArrays(GL_TRIANGLES, 0, g_sphere_cnt);
        glDepthMask(GL_TRUE); glDisable(GL_BLEND);
    }
    p_glUseProgram(g_prog_pbr);
}

/* =========================================================================
 * 2D GPU HUD Batcher + Crisp 5x7 Bitmap Font
 * ========================================================================= */
typedef struct { float x, y, r, g, b, a; } HudVert;
#define MAX_HUD_VERTS 16384
static HudVert g_hud_verts[MAX_HUD_VERTS];
static int g_hud_cnt = 0;
static GLuint g_hud_vao = 0, g_hud_vbo = 0;

static void hud_tri(float x0, float y0, float x1, float y1, float x2, float y2, float r, float g, float b, float a) {
    if (g_hud_cnt + 3 > MAX_HUD_VERTS) return;
    g_hud_verts[g_hud_cnt++] = (HudVert){x0,y0,r,g,b,a};
    g_hud_verts[g_hud_cnt++] = (HudVert){x1,y1,r,g,b,a};
    g_hud_verts[g_hud_cnt++] = (HudVert){x2,y2,r,g,b,a};
}

static void hud_rect(float x, float y, float w, float h, float r, float g, float b, float a) {
    hud_tri(x,y, x+w,y, x+w,y+h, r,g,b,a);
    hud_tri(x,y, x+w,y+h, x,y+h, r,g,b,a);
}

static void hud_slant(float x, float y, float w, float h, float sk, float r, float g, float b, float a) {
    hud_tri(x+sk,y, x+w+sk,y, x+w,y+h, r,g,b,a);
    hud_tri(x+sk,y, x+w,y+h, x,y+h, r,g,b,a);
}

/* Compact 3x5 bitmap font rows (bits 2..0) for fast, tiny binary HUD text */
static const uint8_t* glyph3x5(char c) {
    static const uint8_t G[][5] = {
        {7,5,5,5,7},{2,6,2,2,7},{7,1,7,4,7},{7,1,7,1,7},{5,5,7,1,1}, /* 0-4 */
        {7,4,7,1,7},{7,4,7,5,7},{7,1,1,2,2},{7,5,7,5,7},{7,5,7,1,7}, /* 5-9 */
        {2,5,7,5,5},{6,5,6,5,6},{7,4,4,4,7},{6,5,5,5,6},{7,4,7,4,7}, /* A-E */
        {7,4,7,4,4},{7,4,5,5,7},{5,5,7,5,5},{7,2,2,2,7},{1,1,1,5,7}, /* F-J */
        {5,5,6,5,5},{4,4,4,4,7},{5,7,7,5,5},{5,7,7,7,5},{7,5,5,5,7}, /* K-O */
        {7,5,7,4,4},{7,5,5,7,1},{6,5,6,5,5},{7,4,7,1,7},{7,2,2,2,2}, /* P-T */
        {5,5,5,5,7},{5,5,5,5,2},{5,5,7,7,5},{5,5,2,5,5},{5,5,2,2,2}, /* U-Y */
        {7,1,2,4,7},{0,2,0,2,0},{0,0,7,0,0},{1,2,2,4,4},{0,0,0,0,0}, /* Z : - / sp */
        {0,0,0,0,2},{5,1,2,4,5},                                     /* . % */
        {0,0,0,0,7},{4,4,2,1,1},{0,2,7,2,0},{2,2,2,0,2}              /* _ \ + ! */
    };
    if (c >= '0' && c <= '9') return G[c - '0'];
    if (c >= 'A' && c <= 'Z') return G[10 + (c - 'A')];
    if (c >= 'a' && c <= 'z') return G[10 + (c - 'a')];
    if (c == ':') return G[36];
    if (c == '-') return G[37];
    if (c == '/') return G[38];
    if (c == '.') return G[40];
    if (c == '%') return G[41];
    if (c == '_') return G[42];
    if (c == '\\') return G[43];
    if (c == '+') return G[44];
    if (c == '!') return G[45];
    return G[39];
}

static void hud_text(float x, float y, float sc, const char *s, float r, float g, float b, float a) {
    float cx = x;
    while (*s) {
        const uint8_t *rows = glyph3x5(*s++);
        for (int ry = 0; ry < 5; ry++) {
            for (int rx = 0; rx < 3; rx++) {
                if (rows[ry] & (1 << (2 - rx))) {
                    hud_rect(cx + rx * sc, y + ry * sc, sc, sc, r, g, b, a);
                }
            }
        }
        cx += 4.0f * sc;
    }
}

/* Extra HUD state: Radar, Boss HP bar, Combo, Glory Kill prompt, Dash lines, Damage arc */
#define MAX_RADAR_BLIPS 64
typedef struct { float rx, rz; int kind; } RadarBlip;
static RadarBlip g_radar[MAX_RADAR_BLIPS];
static int g_radar_cnt = 0;
static int g_boss_active = 0;
static float g_boss_hp = 1.0f;
static int g_hud_combo = 0;
static float g_hud_combo_t = 0.0f;
static int g_hud_glory = 0;
static float g_hud_dash_t = 0.0f;
static float g_hud_dmg_ang = 0.0f;

void hal_radar_clear(void) { g_radar_cnt = 0; }
void hal_radar_blip(double rel_x, double rel_z, int kind) {
    if (g_radar_cnt >= MAX_RADAR_BLIPS) return;
    g_radar[g_radar_cnt].rx = (float)rel_x;
    g_radar[g_radar_cnt].rz = (float)rel_z;
    g_radar[g_radar_cnt].kind = kind;
    g_radar_cnt++;
}
void hal_set_boss_bar(int active, double hp_ratio) {
    g_boss_active = active;
    g_boss_hp = (float)hp_ratio;
    if (g_boss_hp < 0.0f) g_boss_hp = 0.0f;
    if (g_boss_hp > 1.0f) g_boss_hp = 1.0f;
}
void hal_set_hud_extra(int combo, double combo_t, int glory_prompt, double dash_t, double dmg_angle) {
    g_hud_combo = combo;
    g_hud_combo_t = (float)combo_t;
    g_hud_glory = glory_prompt;
    g_hud_dash_t = (float)dash_t;
    g_hud_dmg_ang = (float)dmg_angle;
}

static double g_splash_t = 0.0;
static double g_title_t = 0.0;

void hal_set_intro_time(double splash_t, double title_t) {
    g_splash_t = splash_t;
    g_title_t = title_t;
}

static void hud_text_3d(float x, float y, float sc, const char *s, int depth, float r, float g, float b, float a) {
    for (int i = depth; i >= 1; i--) {
        float t = (float)i / (float)depth;
        float ox = (float)i * (sc * 0.19f);
        float oy = (float)i * (sc * 0.24f);
        hud_text(x + ox, y + oy, sc, s,
                 r * (0.28f + 0.18f * (1.0f - t)),
                 g * 0.16f,
                 b * 0.08f + 0.05f * t,
                 a * (0.95f - 0.35f * t));
    }
    hud_text(x, y, sc, s, r, g, b, a);
}

static void hud_text_fade(float x, float y, float sc, const char *s, float start_t, float cur_t, float per_char, float r, float g, float b, float max_a) {
    float cx = x;
    int idx = 0;
    while (*s) {
        char ch = *s++;
        float t0 = start_t + (float)idx * per_char;
        float a = (cur_t - t0) / 0.22f;
        if (a > 0.0f) {
            if (a > 1.0f) a = 1.0f;
            /* Brief electric-cyan leading glow as each letter fades in */
            float glow = (a < 0.92f) ? (1.0f - a) : 0.0f;
            float cr = r + (0.20f - r) * glow * 0.85f;
            float cg = g + (0.95f - g) * glow * 0.85f;
            float cb = b + (1.00f - b) * glow * 0.85f;
            const uint8_t *rows = glyph3x5(ch);
            for (int ry = 0; ry < 5; ry++) {
                for (int rx = 0; rx < 3; rx++) {
                    if (rows[ry] & (1 << (2 - rx))) {
                        hud_rect(cx + rx * sc, y + ry * sc, sc, sc, cr, cg, cb, a * max_a);
                    }
                }
            }
        }
        cx += 4.0f * sc;
        idx++;
    }
}

static void hud_line(float x0, float y0, float x1, float y1, float thick, float r, float g, float b, float a) {
    float dx = x1 - x0, dy = y1 - y0;
    float len = sqrtf(dx * dx + dy * dy);
    if (len < 0.001f) return;
    float nx = -dy / len * (thick * 0.5f);
    float ny =  dx / len * (thick * 0.5f);
    hud_tri(x0 + nx, y0 + ny, x1 + nx, y1 + ny, x1 - nx, y1 - ny, r, g, b, a);
    hud_tri(x0 + nx, y0 + ny, x1 - nx, y1 - ny, x0 - nx, y0 - ny, r, g, b, a);
}

static void hud_fef_grad_rect(float ox, float oy, float s, float total_w,
                              float x, float y, float w, float h, float alpha) {
    /* Dark metallic border */
    float bx = ox + x * s, by = oy + y * s, bw = w * s, bh = h * s;
    hud_rect(bx - 3.0f * s, by - 3.0f * s, bw + 6.0f * s, bh + 6.0f * s, 0.04f, 0.05f, 0.12f, alpha);
    int strips = (int)(w / 14.0f); if (strips < 2) strips = 2;
    float sw = w / (float)strips;
    for (int i = 0; i < strips; i++) {
        float lx = x + (float)i * sw;
        float t = (lx + sw * 0.5f) / total_w;
        if (t < 0.0f) t = 0.0f; if (t > 1.0f) t = 1.0f;
        /* Purple (#4B148C) -> Indigo (#2A3BA8) -> Electric Cyan-Blue (#0A8CE8) */
        float r, g, b;
        if (t < 0.5f) {
            float u = t * 2.0f;
            r = 0.34f + (0.18f - 0.34f) * u;
            g = 0.08f + (0.24f - 0.08f) * u;
            b = 0.56f + (0.72f - 0.56f) * u;
        } else {
            float u = (t - 0.5f) * 2.0f;
            r = 0.18f + (0.04f - 0.18f) * u;
            g = 0.24f + (0.60f - 0.24f) * u;
            b = 0.72f + (0.94f - 0.72f) * u;
        }
        hud_rect(ox + lx * s, by, (sw + 0.6f) * s, bh, r, g, b, alpha);
    }
    /* Crisp inner top/left sheen & bottom dark lip */
    hud_rect(bx, by, bw, 3.0f * s, 0.45f, 0.78f, 1.0f, alpha * 0.35f);
    hud_rect(bx, by + bh - 4.0f * s, bw, 4.0f * s, 0.02f, 0.02f, 0.06f, alpha * 0.55f);
}

static void hud_fef_trace(float ox, float oy, float s, float x0, float y0, float x1, float y1,
                          float alpha, float pulse_phase, float st) {
    hud_line(ox + x0*s, oy + y0*s, ox + x1*s, oy + y1*s, 4.2f*s, 0.03f, 0.04f, 0.10f, alpha * 0.92f);
    hud_line(ox + x0*s, oy + y0*s, ox + x1*s, oy + y1*s, 1.8f*s, 0.25f, 0.68f, 1.0f, alpha * 0.40f);
    /* Animated electric pulse traveling down circuit trace */
    float p = fmodf(st * 1.15f + pulse_phase, 1.0f);
    float px = x0 + (x1 - x0) * p;
    float py = y0 + (y1 - y0) * p;
    hud_rect(ox + (px - 5.0f)*s, oy + (py - 5.0f)*s, 10.0f*s, 10.0f*s, 0.38f, 0.96f, 1.0f, alpha * 0.88f);
    /* Solder pad node at end */
    hud_rect(ox + (x1 - 5.5f)*s, oy + (y1 - 5.5f)*s, 11.0f*s, 11.0f*s, 0.04f, 0.06f, 0.14f, alpha);
    hud_rect(ox + (x1 - 3.0f)*s, oy + (y1 - 3.0f)*s, 6.0f*s, 6.0f*s, 0.32f, 0.86f, 1.0f, alpha * 0.82f);
}

void hal_draw_hud(int hp, int armor, int ammo, int weapon_id, int level, int kills,
                  int total_enemies, int score, double hit_marker, double dash_cd, int state, int fps) {
    hal_flush_world();

    /* 1. HDR Bright-Pass */
    int bw = g_fb_w / 2; if (bw < 64) bw = 64;
    int bh = g_fb_h / 2; if (bh < 64) bh = 64;
    glDisable(GL_DEPTH_TEST);
    glDisable(GL_CULL_FACE);

    p_glBindFramebuffer(GL_FRAMEBUFFER, g_bloom_fbo[0]);
    glViewport(0, 0, bw, bh);
    p_glUseProgram(g_prog_bright);
    p_glActiveTexture(GL_TEXTURE0); glBindTexture(GL_TEXTURE_2D, g_hdr_col);
    p_glUniform1i(p_glGetUniformLocation(g_prog_bright, "uTex"), 0);
    p_glBindVertexArray(g_fsq_vao);
    glDrawArrays(GL_TRIANGLES, 0, 3);

    /* 2. Multi-pass Separable Gaussian Bloom (6 passes = silky 2026 halo) */
    p_glUseProgram(g_prog_blur);
    p_glUniform1i(p_glGetUniformLocation(g_prog_blur, "uTex"), 0);
    for (int i = 0; i < 6; i++) {
        int dst = (i + 1) % 2;
        int src = i % 2;
        float spread = 1.0f + (float)(i / 2) * 1.4f;
        p_glBindFramebuffer(GL_FRAMEBUFFER, g_bloom_fbo[dst]);
        glBindTexture(GL_TEXTURE_2D, g_bloom_col[src]);
        if (i % 2 == 0) p_glUniform2f(p_glGetUniformLocation(g_prog_blur, "uDir"), spread / (float)bw, 0.0f);
        else            p_glUniform2f(p_glGetUniformLocation(g_prog_blur, "uDir"), 0.0f, spread / (float)bh);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }

    /* 3. Final Tone-Mapping & SSAO Composite to Screen */
    p_glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glViewport(0, 0, g_win_w, g_win_h);
    p_glUseProgram(g_prog_comp);
    p_glActiveTexture(GL_TEXTURE0); glBindTexture(GL_TEXTURE_2D, g_hdr_col);
    p_glActiveTexture(GL_TEXTURE1); glBindTexture(GL_TEXTURE_2D, g_hdr_depth);
    p_glActiveTexture(GL_TEXTURE2); glBindTexture(GL_TEXTURE_2D, g_bloom_col[0]);
    p_glUniform1i(p_glGetUniformLocation(g_prog_comp, "uScene"), 0);
    p_glUniform1i(p_glGetUniformLocation(g_prog_comp, "uDepth"), 1);
    p_glUniform1i(p_glGetUniformLocation(g_prog_comp, "uBloom"), 2);
    p_glUniform2f(p_glGetUniformLocation(g_prog_comp, "uInvRes"), 1.0f / (float)g_fb_w, 1.0f / (float)g_fb_h);
    p_glUniform1f(p_glGetUniformLocation(g_prog_comp, "uDmgFlash"), g_dmg_flash);
    p_glUniform1f(p_glGetUniformLocation(g_prog_comp, "uTime"), g_time);
    p_glUniform1f(p_glGetUniformLocation(g_prog_comp, "uChroma"), g_shake);
    float beat_c = 0.5f + 0.5f * sinf(g_time * 13.823f);
    p_glUniform1i(p_glGetUniformLocation(g_prog_comp, "uUseBloom"), g_cfg.bloom);
    p_glUniform1f(p_glGetUniformLocation(g_prog_comp, "uBloomBoost"), 1.0f + beat_c * g_music_intensity * 0.28f);
    p_glUniform1i(p_glGetUniformLocation(g_prog_comp, "uUseSSAO"), g_cfg.ssao);
    glDrawArrays(GL_TRIANGLES, 0, 3);

    /* 4. Crisp GPU Vector HUD */
    g_hud_cnt = 0;
    float W = (float)g_win_w, H = (float)g_win_h;
    float cx = W * 0.5f, cy = H * 0.5f;
    char buf[64];
    int draw_face = 0;
    int face_stage = 0;
    float face_x = 0.0f, face_y = 0.0f, face_w = 0.0f, face_h = 0.0f;
    float face_alpha = 1.0f;
    float face_tr = 1.0f, face_tg = 1.0f, face_tb = 1.0f;

    /* Optional HUD verification hook (--verify-hud) */
    extern int g_verify_hud;
    extern int g_verify_gp_frame;
    extern int g_verify_shot_kind;
    int eff_god = g_hud_god;
    int eff_keys = g_st_keys;
    double eff_berserk = g_st_berserk_t;
    int eff_banner = g_banner_id;
    double eff_banner_t = g_banner_t;
    float eff_dmg = g_dmg_flash;
    if (g_verify_hud && g_ui_screen == 0) {
        g_verify_gp_frame++;
        if (g_verify_gp_frame <= 2) { hp = 100; armor = 100; ammo = 36; weapon_id = 5; eff_dmg = 0.0f; eff_god = 1; eff_keys = 7; eff_banner = 1; eff_banner_t = 2.0; if (g_verify_gp_frame == 2) g_verify_shot_kind = 1; }
        else if (g_verify_gp_frame <= 4) { hp = 38; armor = 25; ammo = 14; weapon_id = 1; eff_dmg = 0.25f; eff_god = 0; eff_berserk = 9.0; eff_keys = 3; eff_banner = 8; eff_banner_t = 2.0; if (g_verify_gp_frame == 4) g_verify_shot_kind = 2; }
        else if (g_verify_gp_frame <= 6) { hp = 8; armor = 0; ammo = 5; weapon_id = 3; eff_dmg = 0.65f; eff_god = 0; eff_berserk = 0.0; eff_keys = 1; eff_banner = 5; eff_banner_t = 2.0; if (g_verify_gp_frame == 6) g_verify_shot_kind = 3; }
        else {
            g_ui_screen = 6;
            hal_set_intermission(0, 12, 12, 2, 2, 74.5, 90.0, 6, 8450, 2.5);
            if (g_verify_gp_frame == 8) g_verify_shot_kind = 4;
        }
    }

    if (g_ui_screen == 0 || g_ui_screen == 4) {
    /* Top Telemetry Strip */
    hud_rect(0, 0, W, 38, 0.03f, 0.04f, 0.06f, 0.55f);
    hud_rect(0, 38, W, 2, 1.0f, 0.35f, 0.08f, 0.7f);
    snprintf(buf, sizeof(buf), "E1M%d", level + 1);
    hud_text(22, 10, 4.0f, buf, 1.0f, 0.55f, 0.12f, 1.0f);
    const char *dtag = (g_hud_diff == 0) ? "EASY" : (g_hud_diff == 1 ? "MED" : (g_hud_diff == 2 ? "HARD" : "INSANE"));
    float dr = (g_hud_diff == 0) ? 0.25f : (g_hud_diff == 1 ? 0.25f : (g_hud_diff == 2 ? 1.0f : 1.0f));
    float dg = (g_hud_diff == 0) ? 1.0f  : (g_hud_diff == 1 ? 0.90f : (g_hud_diff == 2 ? 0.55f : 0.18f));
    float db = (g_hud_diff == 0) ? 0.45f : (g_hud_diff == 1 ? 1.0f  : (g_hud_diff == 2 ? 0.12f : 0.15f));
    hud_text(106, 14, 2.5f, dtag, dr, dg, db, 1.0f);
    snprintf(buf, sizeof(buf), "KILLS %d/%d", kills, total_enemies);
    hud_text(192, 12, 3.0f, buf, 0.90f, 0.94f, 1.0f, 0.95f);
    snprintf(buf, sizeof(buf), "SCORE %d", score);
    hud_text(W * 0.5f - 70, 12, 3.0f, buf, 1.0f, 0.85f, 0.32f, 1.0f);
    if (g_hud_god) {
        float pulse = 0.78f + 0.22f * sinf(g_time * 10.0f);
        hud_slant(W * 0.5f + 130, 6, 152, 26, 6, 0.98f, 0.78f, 0.12f, 0.92f * pulse);
        hud_text(W * 0.5f + 150, 12, 2.6f, "GOD MODE", 0.08f, 0.05f, 0.02f, 1.0f);
    }
    snprintf(buf, sizeof(buf), "FPS %d", fps);
    hud_text(W - 140, 12, 3.0f, buf, 0.25f, 0.95f, 0.60f, 0.95f);

    /* Dynamic Crosshair */
    float gap = 7.0f + g_shake * 14.0f;
    hud_rect(cx - gap - 9, cy - 1.5f, 9, 3, 0.95f, 0.98f, 1.0f, 0.9f);
    hud_rect(cx + gap,     cy - 1.5f, 9, 3, 0.95f, 0.98f, 1.0f, 0.9f);
    hud_rect(cx - 1.5f, cy - gap - 9, 3, 9, 0.95f, 0.98f, 1.0f, 0.9f);
    hud_rect(cx - 1.5f, cy + gap,     3, 9, 0.95f, 0.98f, 1.0f, 0.9f);
    hud_rect(cx - 1.5f, cy - 1.5f,    3, 3, 1.0f, 0.3f, 0.1f, 1.0f);

    /* Hit Marker X */
    if (hit_marker > 0.02) {
        float hm = (float)hit_marker;
        for (int i = 0; i < 4; i++) {
            float sx = (i & 1) ? 1.0f : -1.0f;
            float sy = (i & 2) ? 1.0f : -1.0f;
            hud_rect(cx + sx * 10.0f - 2.0f, cy + sy * 10.0f - 2.0f, 4.0f, 4.0f, 1.0f, 0.22f, 0.08f, hm);
            hud_rect(cx + sx * 15.0f - 1.5f, cy + sy * 15.0f - 1.5f, 3.0f, 3.0f, 1.0f, 0.85f, 0.25f, hm);
        }
    }

    /* Classic Doom Bottom Status Bar (STBAR) with Center 6-Stage Face Portrait */
    {
        float s = H / 720.0f;
        float bar_h = 108.0f * s;
        float bar_y = H - bar_h;
        float bar_a = (g_ui_screen == 4) ? 0.55f : 0.97f;
        float hp_f = (float)hp / 100.0f; if (hp_f > 1.0f) hp_f = 1.0f; if (hp_f < 0.0f) hp_f = 0.0f;
        float ar_f = (float)armor / 100.0f; if (ar_f > 1.0f) ar_f = 1.0f; if (ar_f < 0.0f) ar_f = 0.0f;
        float dash_ready = 1.0f - (float)dash_cd; if (dash_ready < 0.0f) dash_ready = 0.0f; if (dash_ready > 1.0f) dash_ready = 1.0f;

        /* Outer gunmetal chassis + metallic top bevel + amber accent line */
        hud_rect(0, bar_y, W, bar_h, 0.09f, 0.10f, 0.12f, bar_a);
        hud_rect(0, bar_y + 10.0f * s, W, bar_h - 16.0f * s, 0.13f, 0.14f, 0.17f, bar_a * 0.65f);
        hud_rect(0, bar_y + 38.0f * s, W, 2.0f * s, 0.05f, 0.05f, 0.07f, bar_a * 0.65f);
        hud_rect(0, bar_y, W, 3.0f * s, 0.44f, 0.47f, 0.54f, bar_a);
        hud_rect(0, bar_y + 3.0f * s, W, 2.0f * s, 0.98f, 0.36f, 0.08f, bar_a * 0.92f);
        hud_rect(0, H - 3.0f * s, W, 3.0f * s, 0.03f, 0.03f, 0.05f, bar_a);

        /* Recessed steel bay geometry centered around cx */
        float pb_w = 114.0f * s;
        float pb_x = cx - pb_w * 0.5f;
        float bay_y = bar_y + 9.0f * s;
        float bay_h = bar_h - 16.0f * s;
        float side_w = pb_x - 18.0f * s;
        float half_l = side_w * 0.52f;

        float ammo_x = 12.0f * s;
        float ammo_w = half_l - 12.0f * s;
        float hlth_x = ammo_x + ammo_w + 8.0f * s;
        float hlth_w = pb_x - hlth_x - 10.0f * s;

        float armr_x = pb_x + pb_w + 10.0f * s;
        float armr_w = hlth_w;
        float arms_x = armr_x + armr_w + 8.0f * s;
        float arms_w = W - arms_x - 12.0f * s;

        float bxs[5] = { ammo_x, hlth_x, pb_x, armr_x, arms_x };
        float bws[5] = { ammo_w, hlth_w, pb_w, armr_w, arms_w };
        for (int b = 0; b < 5; b++) {
            float bx = bxs[b], bw = bws[b];
            /* Outer raised bevel */
            hud_rect(bx, bay_y, bw, bay_h, 0.22f, 0.24f, 0.28f, bar_a);
            hud_rect(bx, bay_y, bw, 2.0f * s, 0.48f, 0.52f, 0.58f, bar_a);
            hud_rect(bx, bay_y + bay_h - 2.0f * s, bw, 2.0f * s, 0.04f, 0.04f, 0.06f, bar_a);
            /* Inner dark recessed well */
            hud_rect(bx + 4.0f * s, bay_y + 4.0f * s, bw - 8.0f * s, bay_h - 8.0f * s, 0.045f, 0.05f, 0.065f, bar_a);
            /* Corner rivets */
            float rv = 3.5f * s;
            hud_rect(bx + 2.0f * s, bay_y + 2.0f * s, rv, rv, 0.58f, 0.62f, 0.68f, bar_a);
            hud_rect(bx + bw - rv - 2.0f * s, bay_y + 2.0f * s, rv, rv, 0.58f, 0.62f, 0.68f, bar_a);
            hud_rect(bx + 2.0f * s, bay_y + bay_h - rv - 2.0f * s, rv, rv, 0.34f, 0.37f, 0.42f, bar_a);
            hud_rect(bx + bw - rv - 2.0f * s, bay_y + bay_h - rv - 2.0f * s, rv, rv, 0.34f, 0.37f, 0.42f, bar_a);
        }

        /* 1. AMMO Bay (Far Left) */
        const char *wname = "SHOTGUN";
        if (weapon_id == 1) wname = "CHAINGUN";
        else if (weapon_id == 2) wname = "PLASMA";
        else if (weapon_id == 3) wname = "ROCKETS";
        else if (weapon_id == 4) wname = "BFG-9000";
        else if (weapon_id == 5) wname = "FEF9-BLADE";
        hud_text(ammo_x + 14.0f * s, bay_y + 10.0f * s, 2.2f * s, wname, 1.0f, 0.58f, 0.14f, bar_a);
        if (weapon_id == 5) {
            hud_text(ammo_x + 16.0f * s, bay_y + 30.0f * s, 5.4f * s, "INF", 1.0f, 0.45f, 0.12f, bar_a);
        } else {
            snprintf(buf, sizeof(buf), "%d", ammo);
            hud_text(ammo_x + 16.0f * s, bay_y + 30.0f * s, 6.2f * s, buf, 1.0f, 0.88f, 0.42f, bar_a);
        }
        hud_text(ammo_x + 14.0f * s, bay_y + bay_h - 20.0f * s, 2.1f * s, "AMMO", 0.78f, 0.80f, 0.86f, bar_a);
        /* Compact Dash charge strip inside Ammo bay right side */
        float dx0 = ammo_x + ammo_w - 110.0f * s;
        hud_text(dx0, bay_y + 10.0f * s, 2.0f * s, "DASH", 1.0f, 0.80f, 0.28f, bar_a * 0.9f);
        hud_rect(dx0, bay_y + 30.0f * s, 94.0f * s, 10.0f * s, 0.08f, 0.09f, 0.12f, bar_a);
        hud_rect(dx0, bay_y + 30.0f * s, 94.0f * s * dash_ready, 10.0f * s, 1.0f, 0.76f, 0.16f, bar_a);

        /* 2. HEALTH Bay (Mid Left) */
        float crit_pulse = 0.72f + 0.28f * sinf(g_time * 12.0f);
        float hr = (hp >= 65) ? 0.24f : ((hp >= 25) ? 1.0f : 1.0f);
        float hg = (hp >= 65) ? 0.96f : ((hp >= 25) ? 0.74f : 0.16f * crit_pulse);
        float hb = (hp >= 65) ? 0.42f : ((hp >= 25) ? 0.14f : 0.12f * crit_pulse);
        snprintf(buf, sizeof(buf), "%d%%", hp);
        hud_text(hlth_x + 22.0f * s, bay_y + 16.0f * s, 6.2f * s, buf, hr, hg, hb, bar_a);
        float hb_x = hlth_x + 14.0f * s, hb_w = hlth_w - 28.0f * s;
        hud_rect(hb_x, bay_y + bay_h - 32.0f * s, hb_w, 10.0f * s, 0.10f, 0.05f, 0.05f, bar_a);
        hud_rect(hb_x, bay_y + bay_h - 32.0f * s, hb_w * hp_f, 10.0f * s, hr, hg, hb, bar_a);
        hud_text(hlth_x + 14.0f * s, bay_y + bay_h - 19.0f * s, 2.1f * s, "HEALTH", 0.85f, 0.86f, 0.90f, bar_a);

        /* 3. CENTER PORTRAIT BAY (6-Stage Progressive Damage Face) */
        float well_x = pb_x + 6.0f * s;
        float well_y = bay_y + 6.0f * s;
        float well_w = pb_w - 12.0f * s;
        float well_h = bay_h - 12.0f * s;

        int stage = 0;
        if (eff_god) stage = 0;
        else if (state == 2 || hp < 12) stage = 5;
        else if (hp < 25) stage = 4;
        else if (hp < 45) stage = 3;
        else if (hp < 65) stage = 2;
        else if (hp < 85) stage = 1;
        else stage = 0;

        /* Portrait backing glow: gold in God Mode, crimson when dying/hit/berserk, emerald on secret/pickup */
        float br = 0.12f, bg = 0.13f, bb = 0.16f;
        if (eff_god) {
            br = 0.38f; bg = 0.28f; bb = 0.06f;
        } else if (eff_berserk > 0.05) {
            float bp = 0.5f + 0.5f * sinf(g_time * 14.0f);
            br = 0.38f + 0.28f * bp; bg = 0.06f; bb = 0.04f;
        } else if (g_st_face_ev_t > 0.05 && (g_st_face_ev == 1 || g_st_face_ev == 4)) {
            br = 0.10f; bg = 0.34f; bb = 0.18f;
        } else if (stage == 5) {
            float p5 = 0.5f + 0.5f * sinf(g_time * 9.0f);
            br = 0.28f + 0.24f * p5; bg = 0.03f; bb = 0.03f;
        } else if (stage == 4) {
            br = 0.22f; bg = 0.05f; bb = 0.06f;
        }
        if (eff_dmg > 0.05f) {
            br += eff_dmg * 0.45f;
            if (br > 0.90f) br = 0.90f;
        }
        hud_rect(well_x, well_y, well_w, well_h, br, bg, bb, bar_a);
        hud_rect(well_x, well_y, well_w, 2.0f * s, 0.02f, 0.02f, 0.03f, bar_a);

        /* Reactive Doom Portrait: idle glance, hit directional look, recoil & pickup grin bounce */
        float sway_x = sinf(g_time * 0.85f) * 3.0f * s;
        float sway_y = fabsf(sinf(g_time * 2.2f)) * 0.9f * s;
        if (eff_dmg > 0.05f && !eff_god) {
            sway_x = sinf(g_hud_dmg_ang) * 5.0f * s + sinf(g_time * 58.0f) * 3.5f * eff_dmg * s;
        }
        if (g_st_face_ev_t > 0.05 && (g_st_face_ev == 1 || g_st_face_ev == 4)) {
            sway_y -= 2.8f * s;
        }

        /* Fit 128:144 (8:9) portrait cleanly inside recessed steel well */
        float asp = (g_face_fh > 0) ? ((float)g_face_fw / (float)g_face_fh) : (128.0f / 144.0f);
        face_h = well_h - 2.0f * s;
        face_w = face_h * asp;
        if (face_w > well_w - 2.0f * s) {
            face_w = well_w - 2.0f * s;
            face_h = face_w / asp;
        }
        face_x = cx - face_w * 0.5f + sway_x;
        face_y = well_y + well_h - face_h + sway_y;
        face_stage = stage;
        face_alpha = (g_ui_screen == 4) ? 0.35f : 1.0f;
        face_tr = 1.0f + eff_dmg * 0.28f;
        face_tg = 1.0f - eff_dmg * 0.18f;
        face_tb = 1.0f - eff_dmg * 0.18f;
        if (eff_berserk > 0.05) { face_tr = 1.24f; face_tg = 0.82f; face_tb = 0.78f; }
        if (eff_god) { face_tr = 1.08f; face_tg = 1.02f; face_tb = 0.85f; }
        draw_face = (g_tex_faces != 0 && g_face_count > 0);

        /* 4. ARMOR Bay (Mid Right) */
        snprintf(buf, sizeof(buf), "%d%%", armor);
        hud_text(armr_x + 22.0f * s, bay_y + 16.0f * s, 6.2f * s, buf, 0.30f, 0.88f, 1.0f, bar_a);
        float ab_x = armr_x + 14.0f * s, ab_w = armr_w - 28.0f * s;
        hud_rect(ab_x, bay_y + bay_h - 32.0f * s, ab_w, 10.0f * s, 0.05f, 0.08f, 0.11f, bar_a);
        hud_rect(ab_x, bay_y + bay_h - 32.0f * s, ab_w * ar_f, 10.0f * s, 0.18f, 0.80f, 1.0f, bar_a);
        hud_text(armr_x + 14.0f * s, bay_y + bay_h - 19.0f * s, 2.1f * s, "ARMOR", 0.85f, 0.86f, 0.90f, bar_a);

        /* 5. ARMS Bay (Far Right): 6 Weapon Slots + R/B/Y Keycard LEDs + Secrets */
        hud_text(arms_x + 14.0f * s, bay_y + 10.0f * s, 2.1f * s, "ARMS", 0.85f, 0.86f, 0.90f, bar_a);
        /* 3 Keycard LED Indicators */
        const char *klbls[3] = { "R", "B", "Y" };
        float krgb[3][3] = { {1.0f,0.16f,0.14f}, {0.18f,0.62f,1.0f}, {1.0f,0.88f,0.12f} };
        for (int k = 0; k < 3; k++) {
            int have = (eff_keys & (1 << k)) != 0;
            float kx = arms_x + arms_w - 92.0f * s + (float)k * 26.0f * s;
            float ky = bay_y + 8.0f * s;
            hud_rect(kx, ky, 22.0f * s, 16.0f * s,
                     have ? krgb[k][0] : 0.12f, have ? krgb[k][1] : 0.13f, have ? krgb[k][2] : 0.16f, bar_a);
            hud_text(kx + 6.0f * s, ky + 3.0f * s, 1.7f * s, klbls[k], have ? 0.05f : 0.55f, have ? 0.05f : 0.55f, have ? 0.05f : 0.60f, bar_a);
        }
        snprintf(buf, sizeof(buf), "E1M%d  %d/%d  SEC %d/%d", level + 1, kills, total_enemies, g_st_sec_f, g_st_sec_t);
        hud_text(arms_x + 14.0f * s, bay_y + bay_h - 19.0f * s, 1.85f * s, buf, 0.72f, 0.78f, 0.86f, bar_a);
        float slot_gap = 5.0f * s;
        float slot_w = (arms_w - 28.0f * s - slot_gap * 5.0f) / 6.0f;
        if (slot_w > 42.0f * s) slot_w = 42.0f * s;
        for (int i = 0; i < 6; i++) {
            float sx = arms_x + 14.0f * s + (float)i * (slot_w + slot_gap);
            int act = (i == weapon_id);
            hud_rect(sx, bay_y + 30.0f * s, slot_w, 34.0f * s,
                     act ? 0.98f : 0.11f, act ? 0.40f : 0.12f, act ? 0.08f : 0.15f, bar_a);
            hud_rect(sx + 2.0f * s, bay_y + 32.0f * s, slot_w - 4.0f * s, 3.0f * s,
                     act ? 1.0f : 0.28f, act ? 0.78f : 0.30f, act ? 0.35f : 0.34f, bar_a * 0.85f);
            snprintf(buf, sizeof(buf), "%d", i + 1);
            hud_text(sx + slot_w * 0.5f - 6.0f * s, bay_y + 39.0f * s, 3.2f * s, buf,
                     1.0f, 1.0f, 1.0f, act ? bar_a : bar_a * 0.58f);
        }

        /* Berserk Overdrive Bar directly above STBAR */
        if (eff_berserk > 0.05) {
            float bt = (float)(eff_berserk / 15.0); if (bt > 1.0f) bt = 1.0f;
            float bp = 0.72f + 0.28f * sinf(g_time * 12.0f);
            hud_slant(cx - 140.0f * s, bar_y - 26.0f * s, 280.0f * s, 20.0f * s, 6.0f * s, 0.25f, 0.03f, 0.03f, 0.88f);
            hud_rect(cx - 130.0f * s, bar_y - 11.0f * s, 260.0f * s * bt, 4.0f * s, 1.0f, 0.28f, 0.08f, 0.96f);
            hud_text(cx - 98.0f * s, bar_y - 24.0f * s, 2.0f * s, "BERSERK OVERDRIVE", 1.0f, 0.42f, 0.18f, bp);
        }

        /* Centered Notification Banner (Secrets, Keycards, Locked Doors) */
        if (eff_banner > 0 && eff_banner_t > 0.05) {
            const char *bt_txt = "";
            float bcr = 1.0f, bcg = 0.85f, bcb = 0.22f;
            if (eff_banner == 1) { bt_txt = "SECRET FOUND!"; bcr = 0.25f; bcg = 1.0f; bcb = 0.55f; }
            else if (eff_banner == 2) { bt_txt = "RED KEYCARD ACQUIRED"; bcr = 1.0f; bcg = 0.22f; bcb = 0.18f; }
            else if (eff_banner == 3) { bt_txt = "BLUE KEYCARD ACQUIRED"; bcr = 0.22f; bcg = 0.72f; bcb = 1.0f; }
            else if (eff_banner == 4) { bt_txt = "YELLOW KEYCARD ACQUIRED"; bcr = 1.0f; bcg = 0.90f; bcb = 0.16f; }
            else if (eff_banner == 5) { bt_txt = "LOCKED: NEED RED KEYCARD"; bcr = 1.0f; bcg = 0.25f; bcb = 0.20f; }
            else if (eff_banner == 6) { bt_txt = "LOCKED: NEED BLUE KEYCARD"; bcr = 0.28f; bcg = 0.75f; bcb = 1.0f; }
            else if (eff_banner == 7) { bt_txt = "LOCKED: NEED YELLOW KEYCARD"; bcr = 1.0f; bcg = 0.88f; bcb = 0.20f; }
            else if (eff_banner == 8) { bt_txt = "BERSERK OVERDRIVE!"; bcr = 1.0f; bcg = 0.30f; bcb = 0.14f; }
            else if (eff_banner == 9) { bt_txt = "FEF9-BLADE AMMO SHRED"; bcr = 1.0f; bcg = 0.65f; bcb = 0.16f; }
            float ba = (float)eff_banner_t; if (ba > 1.0f) ba = 1.0f;
            hud_slant(cx - 210.0f * s, 94.0f * s, 420.0f * s, 32.0f * s, 8.0f * s, 0.04f, 0.05f, 0.08f, 0.86f * ba);
            hud_text(cx - 180.0f * s, 102.0f * s, 2.5f * s, bt_txt, bcr, bcg, bcb, ba);
        }
    }

    /* Tactical Mini-Radar with Live Maze Walls (top-right below HUD bar) */
    {
        float rsz = 148.0f;
        float rx0 = W - rsz - 20.0f;
        float ry0 = 54.0f;
        float rcx = rx0 + rsz * 0.5f;
        float rcy = ry0 + rsz * 0.5f;
        hud_rect(rx0 - 2, ry0 - 2, rsz + 4, rsz + 4, 1.0f, 0.42f, 0.10f, 0.65f);
        hud_rect(rx0, ry0, rsz, rsz, 0.02f, 0.03f, 0.06f, 0.80f);
        hud_rect(rx0, rcy - 0.5f, rsz, 1, 0.20f, 0.48f, 0.62f, 0.28f);
        hud_rect(rcx - 0.5f, ry0, 1, rsz, 0.20f, 0.48f, 0.62f, 0.28f);
        hud_tri(rcx, rcy, rcx - 38, ry0 + 6, rcx + 38, ry0 + 6, 0.15f, 0.85f, 1.0f, 0.10f);

        float scale = (rsz * 0.46f) / 26.0f;
        float tile_px = 3.0f * scale;
        float cy_r = cosf(g_cam_yaw);
        float sy_r = sinf(g_cam_yaw);
        float half_lim = rsz * 0.46f - tile_px * 0.45f;
        for (int tz = 0; tz < g_map_h; tz++) {
            for (int tx = 0; tx < g_map_w; tx++) {
                int t = g_tiles[tz * MAX_MAP + tx];
                if (t == 0) continue;
                float dx = ((float)tx + 0.5f) * 3.0f - g_cam_pos.x;
                float dz = ((float)tz + 0.5f) * 3.0f - g_cam_pos.z;
                float rx = dx * cy_r + dz * sy_r;
                float rz = dx * sy_r - dz * cy_r;
                float bx = rx * scale;
                float by = -rz * scale;
                if (fabsf(bx) > half_lim || fabsf(by) > half_lim) continue;
                if (t == 1 || t == 2) {
                    hud_rect(rcx + bx - tile_px*0.5f, rcy + by - tile_px*0.5f, tile_px, tile_px, 0.36f, 0.58f, 0.72f, 0.62f);
                } else if (t == 3) {
                    hud_rect(rcx + bx - tile_px*0.42f, rcy + by - tile_px*0.42f, tile_px*0.84f, tile_px*0.84f, 0.82f, 0.64f, 0.28f, 0.78f);
                } else if (t == 4) {
                    hud_rect(rcx + bx - tile_px*0.5f, rcy + by - tile_px*0.5f, tile_px, tile_px, 0.95f, 0.34f, 0.06f, 0.42f);
                } else if (t == 6) {
                    hud_rect(rcx + bx - tile_px*0.5f, rcy + by - tile_px*0.5f, tile_px, tile_px, 1.0f, 0.82f, 0.16f, 0.90f);
                }
            }
        }

        for (int i = 0; i < g_radar_cnt; i++) {
            float bx = g_radar[i].rx * scale;
            float by = -g_radar[i].rz * scale;
            float max_r = rsz * 0.45f;
            float len = sqrtf(bx*bx + by*by);
            if (len > max_r) { bx = bx * max_r / len; by = by * max_r / len; }
            int k = g_radar[i].kind;
            float br = 1.0f, bg = 0.5f, bb = 0.1f, bs = 5.0f;
            if (k == 1) { br = 1.0f; bg = 0.18f; bb = 0.12f; bs = 6.0f; }
            else if (k == 2) { br = 1.0f; bg = 0.22f; bb = 0.85f; bs = 6.0f; }
            else if (k == 3) { br = 1.0f; bg = 0.88f; bb = 0.15f; bs = 8.0f; }
            else if (k == 4) { br = 0.2f; bg = 1.0f; bb = 0.45f; bs = 4.0f; }
            else if (k == 5) { br = 0.15f; bg = 0.92f; bb = 1.0f; bs = 7.0f; }
            hud_rect(rcx + bx - bs*0.5f, rcy + by - bs*0.5f, bs, bs, br, bg, bb, 0.95f);
        }
        hud_tri(rcx, rcy - 5, rcx - 4, rcy + 4, rcx + 4, rcy + 4, 0.95f, 1.0f, 1.0f, 1.0f);
        hud_text(rx0 + 6, ry0 + rsz + 5, 2.0f, "AUTOMAP", 0.72f, 0.85f, 0.95f, 0.85f);
    }

    /* Cyber-Baron Boss Health Bar (top-center) */
    if (g_boss_active) {
        float bw = 460.0f;
        float bx = cx - bw * 0.5f;
        float by = 56.0f;
        hud_text(cx - 105, by - 1, 2.6f, "CYBER-BARON", 1.0f, 0.32f, 0.18f, 1.0f);
        hud_slant(bx - 3, by + 16, bw + 6, 18, 6, 0.95f, 0.28f, 0.10f, 0.75f);
        hud_slant(bx, by + 19, bw, 12, 5, 0.08f, 0.02f, 0.02f, 0.88f);
        hud_slant(bx, by + 19, bw * g_boss_hp, 12, 5, 1.0f, 0.16f + g_boss_hp * 0.25f, 0.08f, 0.96f);
    }

    /* Combo Multiplier Badge */
    if (g_hud_combo >= 2) {
        float bx = 24.0f, by = 56.0f;
        hud_slant(bx, by, 148, 34, 8, 0.06f, 0.03f, 0.02f, 0.78f);
        snprintf(buf, sizeof(buf), "COMBO X%d", g_hud_combo);
        hud_text(bx + 14, by + 8, 2.8f, buf, 1.0f, 0.84f, 0.20f, 1.0f);
        float ct = g_hud_combo_t; if (ct < 0) ct = 0; if (ct > 1) ct = 1;
        hud_rect(bx + 8, by + 29, 130 * ct, 3, 1.0f, 0.52f, 0.08f, 0.95f);
    }

    /* Glory Kill Prompt */
    if (g_hud_glory) {
        float pulse = 0.75f + 0.25f * sinf(g_time * 18.0f);
        hud_rect(cx - 106, cy + 44, 212, 26, 0.04f, 0.16f, 0.22f, 0.78f);
        hud_text(cx - 94, cy + 50, 2.8f, "F GLORY KILL", 0.25f, 1.0f, 1.0f, pulse);
    }

    /* Dash Speed Lines around screen perimeter */
    if (g_hud_dash_t > 0.01f) {
        float a = g_hud_dash_t * 0.65f;
        for (int i = 0; i < 12; i++) {
            float ang = (float)i * 0.5236f + g_time * 4.0f;
            float dx = cosf(ang), dy = sinf(ang);
            float r0 = W * 0.34f, r1 = W * 0.55f;
            hud_tri(cx + dx*r0, cy + dy*r0*0.6f,
                    cx + dx*r1 - dy*5, cy + dy*r1*0.6f + dx*5,
                    cx + dx*r1 + dy*5, cy + dy*r1*0.6f - dx*5,
                    0.55f, 0.92f, 1.0f, a);
        }
    }

    /* Directional Damage Arc indicator */
    if (g_dmg_flash > 0.05f) {
        float dx = sinf(g_hud_dmg_ang), dy = -cosf(g_hud_dmg_ang);
        float px = cx + dx * 120.0f, py = cy + dy * 120.0f;
        hud_tri(px + dx*18, py + dy*18, px - dy*26, py + dx*26, px + dy*26, py - dx*26, 1.0f, 0.12f, 0.06f, g_dmg_flash * 0.85f);
    }

    /* Banner overlays for Dead / Victory */
    } /* end if (g_ui_screen == 0 || g_ui_screen == 4) */
    if (g_ui_screen == 0) {
        if (g_sr_active) {
            int tot_cs = (int)(g_sr_time * 100.0);
            int mins = tot_cs / 6000;
            int secs = (tot_cs / 100) % 60;
            int cs = tot_cs % 100;
            hud_slant(cx - 210, 46, 420, 28, 8, 0.03f, 0.06f, 0.10f, 0.80f);
            snprintf(buf, sizeof(buf), "SPEEDRUN %02d:%02d.%02d  FLR %d  SEED %d", mins, secs, cs, g_sr_floor, g_sr_seed);
            hud_text(cx - 196, 54, 2.3f, buf, 0.25f, 1.0f, 0.85f, 1.0f);
        }
        if (state == 2) {
            hud_rect(0, cy - 64, W, 128, 0.15f, 0.02f, 0.02f, 0.82f);
            hud_text(cx - 190, cy - 28, 8.0f, "YOU DIED", 1.0f, 0.18f, 0.12f, 1.0f);
            hud_text(cx - 160, cy + 32, 3.2f, "PRESS R TO RESTART", 0.95f, 0.95f, 0.95f, 0.95f);
        } else if (state == 3) {
            hud_rect(0, cy - 64, W, 128, 0.02f, 0.12f, 0.08f, 0.82f);
            hud_text(cx - 210, cy - 28, 7.0f, "HELL CONQUERED", 0.25f, 1.0f, 0.55f, 1.0f);
            hud_text(cx - 160, cy + 32, 3.2f, "PRESS R TO PLAY AGAIN", 0.95f, 0.95f, 0.95f, 0.95f);
        }
    }

    /* Fullscreen AAA Menu Overlays (Main / Settings / About / Pause / Splash) */
    if (g_ui_screen == 5) {
        /* Black-screen animated FEF circuit logo + letter-by-letter tagline fade-in */
        float st = (float)g_splash_t;
        float ui_s = W / 1280.0f;
        float logo_in = st / 0.55f; if (logo_in < 0.0f) logo_in = 0.0f; if (logo_in > 1.0f) logo_in = 1.0f;
        float fade_out = 1.0f;
        if (st > 3.75f) fade_out = (4.20f - st) / 0.45f;
        if (fade_out < 0.0f) fade_out = 0.0f; if (fade_out > 1.0f) fade_out = 1.0f;
        float logo_a = logo_in * fade_out;

        /* Pure jet-black screen */
        hud_rect(0, 0, W, H, 0.0f, 0.0f, 0.0f, 1.0f);

        /* Subtle purple-to-cyan halo behind the FEF circuit logo */
        float total_w = 654.0f;
        float total_h = 278.0f;
        float ls = 0.92f * ui_s * (0.94f + 0.06f * logo_in);
        float ox = cx - (total_w * ls) * 0.5f;
        float oy = cy - (total_h * ls) * 0.5f - 42.0f * ui_s;
        hud_rect(ox - 24*ls, oy - 16*ls, 240*ls, 310*ls, 0.30f, 0.06f, 0.52f, 0.14f * logo_a);
        hud_rect(ox + 210*ls, oy - 16*ls, 240*ls, 310*ls, 0.14f, 0.22f, 0.68f, 0.14f * logo_a);
        hud_rect(ox + 440*ls, oy - 16*ls, 240*ls, 310*ls, 0.04f, 0.55f, 0.92f, 0.14f * logo_a);

        /* Letter 1: F */
        hud_fef_grad_rect(ox, oy, ls, total_w,   0,   0,  64, 278, logo_a);
        hud_fef_grad_rect(ox, oy, ls, total_w,  64,   0, 134,  62, logo_a);
        hud_fef_grad_rect(ox, oy, ls, total_w,  64, 108, 114,  58, logo_a);

        /* Letter 2: E */
        hud_fef_grad_rect(ox, oy, ls, total_w, 224,   0,  64, 278, logo_a);
        hud_fef_grad_rect(ox, oy, ls, total_w, 288,   0, 138,  62, logo_a);
        hud_fef_grad_rect(ox, oy, ls, total_w, 288, 108, 116,  58, logo_a);
        hud_fef_grad_rect(ox, oy, ls, total_w, 288, 216, 138,  62, logo_a);

        /* Letter 3: F */
        hud_fef_grad_rect(ox, oy, ls, total_w, 454,   0,  64, 278, logo_a);
        hud_fef_grad_rect(ox, oy, ls, total_w, 518,   0, 136,  62, logo_a);
        hud_fef_grad_rect(ox, oy, ls, total_w, 518, 108, 116,  58, logo_a);

        /* Diagonal fractured circuit seams linking F -> E -> F */
        hud_line(ox + 150*ls, oy + 62*ls, ox + 224*ls, oy + 0*ls,  10*ls, 0.0f, 0.0f, 0.0f, logo_a);
        hud_line(ox + 224*ls, oy + 108*ls, ox + 288*ls, oy + 166*ls, 8*ls, 0.0f, 0.0f, 0.0f, logo_a);
        hud_line(ox + 382*ls, oy + 278*ls, ox + 454*ls, oy + 216*ls, 10*ls, 0.0f, 0.0f, 0.0f, logo_a);

        /* Animated internal PCB circuit traces & electric pulses */
        hud_fef_trace(ox, oy, ls,  24, 250,  24,  30, logo_a, 0.05f, st);
        hud_fef_trace(ox, oy, ls,  24,  30, 174,  30, logo_a, 0.25f, st);
        hud_fef_trace(ox, oy, ls,  42, 138, 154, 138, logo_a, 0.48f, st);
        hud_fef_trace(ox, oy, ls, 248,  30, 248, 246, logo_a, 0.18f, st);
        hud_fef_trace(ox, oy, ls, 248,  30, 404,  30, logo_a, 0.42f, st);
        hud_fef_trace(ox, oy, ls, 266, 138, 382, 138, logo_a, 0.65f, st);
        hud_fef_trace(ox, oy, ls, 248, 246, 404, 246, logo_a, 0.80f, st);
        hud_fef_trace(ox, oy, ls, 478, 250, 478,  30, logo_a, 0.12f, st);
        hud_fef_trace(ox, oy, ls, 478,  30, 630,  30, logo_a, 0.36f, st);
        hud_fef_trace(ox, oy, ls, 496, 138, 610, 138, logo_a, 0.60f, st);
        /* Tiny circuit cross-bridges */
        hud_fef_trace(ox, oy, ls, 174,  30, 248,  30, logo_a * 0.6f, 0.30f, st);
        hud_fef_trace(ox, oy, ls, 404, 246, 478, 246, logo_a * 0.6f, 0.72f, st);

        /* Letter-by-letter fade-in tagline underneath the logo */
        const char *tagline = "BUILT ON FRANK EDWARD FORRESTER 9000 PROGRAMMING LANGUAGE.";
        float tag_sc = 3.1f * ui_s;
        float tag_w = 58.0f * 4.0f * tag_sc - tag_sc;
        float tag_x = cx - tag_w * 0.5f;
        float tag_y = oy + total_h * ls + 48.0f * ui_s;
        hud_text_fade(tag_x, tag_y, tag_sc, tagline, 0.80f, st, 0.042f, 0.92f, 0.96f, 1.0f, fade_out);

        hud_text(cx - 132.0f * ui_s, H - 36.0f * ui_s, 2.0f * ui_s, "PRESS ANY KEY TO SKIP", 0.42f, 0.48f, 0.58f, 0.70f * fade_out);
    } else if (g_ui_screen == 1) {
        /* Epic 2-Stage Animated Start Screen:
         * Stage A (0..1.05s): "FEF9" bursts OUT of the screen in 3D with shockwaves!
         * Stage B (1.05..1.85s): "_D00/\/\+9000!" slams out right next to it!
         * Stage C (1.85s+): Full 3D extruded title + floating embers + sliding AAA menu! */
        float tt = (float)g_title_t;
        hud_rect(0, 0, W, H, 0.01f, 0.02f, 0.04f, 0.46f);

        /* Ambient fiery ember particles floating up across start screen */
        for (int i = 0; i < 24; i++) {
            float px = fmodf((float)i * 97.3f + sinf(tt * 1.4f + (float)i) * 40.0f, W);
            float py = H - fmodf(tt * (48.0f + (float)(i % 5) * 14.0f) + (float)i * 53.0f, H + 40.0f);
            float esz = 3.0f + (float)(i % 3) * 2.0f;
            hud_rect(px, py, esz, esz, 1.0f, 0.42f + (float)(i % 3) * 0.16f, 0.08f, 0.62f);
        }

        if (tt < 1.05f) {
            /* STAGE A: "FEF9" bursts OUT of the screen straight toward the viewer! */
            float sc;
            if (tt < 0.68f) {
                float u = tt / 0.68f;
                sc = 1.8f + u * u * u * 23.0f; /* zooms violently out of screen! */
            } else {
                float u = (tt - 0.68f) / 0.37f;
                sc = 24.8f - u * (24.8f - 11.5f) + sinf(u * (float)M_PI) * 1.8f;
            }
            float w4 = 15.0f * sc;
            float h5 = 5.0f * sc;
            float lx = cx - w4 * 0.5f;
            float ly = cy - h5 * 0.5f - (tt > 0.68f ? (tt - 0.68f) * 260.0f : 0.0f);

            /* Perspective shockwave burst rings on slam */
            if (tt > 0.55f) {
                float b = (tt - 0.55f) / 0.50f; if (b > 1.0f) b = 1.0f;
                float ring_w = 180.0f + b * 960.0f;
                float ring_h = 80.0f + b * 480.0f;
                hud_rect(cx - ring_w*0.5f, cy - ring_h*0.5f, ring_w, 6, 1.0f, 0.58f, 0.12f, (1.0f - b) * 0.85f);
                hud_rect(cx - ring_w*0.5f, cy + ring_h*0.5f, ring_w, 6, 1.0f, 0.58f, 0.12f, (1.0f - b) * 0.85f);
                /* Speed burst rays radiating behind FEF9 */
                for (int r = 0; r < 14; r++) {
                    float a = (float)r * 0.4488f + tt * 1.2f;
                    float dx = cosf(a), dy = sinf(a);
                    hud_tri(cx, cy, cx + dx * 680 - dy * 12, cy + dy * 420 + dx * 12,
                            cx + dx * 680 + dy * 12, cy + dy * 420 - dx * 12,
                            1.0f, 0.42f, 0.06f, (1.0f - b) * 0.28f);
                }
            }

            /* 6 receding 3D extrusion/motion-trail ghosts flying out of the screen */
            for (int g = 6; g >= 1; g--) {
                float gsc = sc * (1.0f - (float)g * 0.105f);
                float glx = cx - (15.0f * gsc) * 0.5f;
                float gly = (ly + h5 * 0.5f) - (5.0f * gsc) * 0.5f;
                float ga = 0.55f - (float)g * 0.075f;
                hud_text(glx, gly, gsc, "FEF9", 1.0f, 0.22f + (float)(6-g)*0.08f, 0.05f, ga);
            }
            /* Blazing front chrome-white / amber "FEF9" */
            hud_text_3d(lx, ly, sc, "FEF9", 5, 1.0f, 0.94f, 0.82f, 1.0f);
        } else {
            /* STAGE B & C: Full "FEF9_D00/\/\+9000!" slamming into place + Menu! */
            float sc = 11.2f;
            float full_w = 71.0f * sc; /* 18 chars exact width */
            float fx = cx - full_w * 0.5f;
            float fy = 92.0f;

            float s_prog = (tt - 1.05f) / 0.48f;
            if (s_prog < 0.0f) s_prog = 0.0f;
            if (s_prog > 1.0f) s_prog = 1.0f;
            float ease = 1.0f - (1.0f - s_prog) * (1.0f - s_prog) * (1.0f - s_prog);
            float suf_offset_x = (1.0f - ease) * 520.0f;
            float flash = (s_prog < 0.6f) ? (1.0f - s_prog / 0.6f) : 0.0f;

            /* Fiery horizontal laser slash line behind logo */
            hud_rect(0, fy + 26, W, 6 + flash * 18.0f, 1.0f, 0.42f, 0.08f, 0.28f + flash * 0.55f);
            hud_rect(cx - full_w*0.52f, fy + 74, full_w * 1.04f, 4, 0.25f, 0.94f, 1.0f, 0.88f);

            /* 3D Extruded "FEF9" (locked on left of title) */
            float f_lerp_x = (cx - (15.0f * sc) * 0.5f) * (1.0f - ease) + fx * ease;
            hud_text_3d(f_lerp_x, fy, sc, "FEF9", 6, 1.0f, 0.42f, 0.08f, 1.0f);
            hud_text(f_lerp_x, fy, sc, "FEF9", 1.0f, 0.92f, 0.72f, 0.42f);

            /* "_D00/\/\+9000!" slamming in right beside "FEF9" */
            float sx = fx + 16.0f * sc + suf_offset_x;
            hud_text_3d(sx, fy, sc, "_D00/\\/\\+9000!", 6, 0.96f, 0.22f, 0.08f, ease);
            hud_text(sx, fy, sc, "_D00/\\/\\+9000!", 1.0f, 0.95f, 0.96f, ease * 0.65f);

            /* Subtitle badge */
            if (tt > 1.35f) {
                float sa = (tt - 1.35f) / 0.35f; if (sa > 1.0f) sa = 1.0f;
                hud_slant(cx - 230, fy + 88, 460, 28, 8, 0.04f, 0.08f, 0.14f, 0.82f * sa);
                hud_text(cx - 198, fy + 95, 2.7f, "BUILT ON FEF9  -  RAY-TRACED", 0.28f, 0.94f, 1.0f, sa);
            }

            /* Sliding AAA Menu Buttons (6 items incl. Difficulty selector!) */
            if (tt > 1.40f) {
                const char *diff_lbl = "DIFF: EASY 3 LVL";
                float d_r = 0.25f, d_g = 1.0f, d_b = 0.45f;
                if (g_hud_diff == 1) { diff_lbl = "DIFF: MED 3 LVL"; d_r = 0.25f; d_g = 0.92f; d_b = 1.0f; }
                else if (g_hud_diff == 2) { diff_lbl = "DIFF: HARD 5 LVL"; d_r = 1.0f; d_g = 0.58f; d_b = 0.12f; }
                else if (g_hud_diff == 3) { diff_lbl = "DIFF: INSANE 7 LVL"; d_r = 1.0f; d_g = 0.18f; d_b = 0.16f; }
                const char *items[6] = { "CAMPAIGN", diff_lbl, "PROCEDURAL SPEEDRUN", "SETTINGS", "ABOUT", "QUIT" };
                for (int i = 0; i < 6; i++) {
                    float mp = (tt - 1.40f - (float)i * 0.05f) / 0.26f;
                    if (mp < 0.0f) continue;
                    if (mp > 1.0f) mp = 1.0f;
                    float me = 1.0f - (1.0f - mp) * (1.0f - mp);
                    int sel = (g_ui_cursor == i);
                    float slide = (1.0f - me) * -140.0f;
                    float iy = 236.0f + (float)i * 54.0f;
                    float bx = cx - 245.0f + slide;
                    hud_slant(bx, iy, 490, 44, 10,
                              sel ? 0.98f : 0.04f,
                              sel ? 0.34f : 0.06f,
                              sel ? 0.06f : 0.10f,
                              (sel ? 0.94f : 0.78f) * me);
                    if (sel) hud_rect(bx + 10, iy + 4, 6, 36, 0.30f, 0.96f, 1.0f, me);
                    float tr = (i == 1 && !sel) ? d_r : 1.0f;
                    float tg = (i == 1 && !sel) ? d_g : (sel ? 1.0f : 0.84f);
                    float tb = (i == 1 && !sel) ? d_b : (sel ? 0.95f : 0.90f);
                    hud_text(bx + 30, iy + 13, 3.2f, items[i], tr, tg, tb, me);
                }
            }

            /* Footer bar + Compact Top-3 High Scores Strip */
            if (g_lb_camp_n > 0) {
                char lbuf[96];
                snprintf(lbuf, sizeof(lbuf), "TOP SCORE: %d  (E1M%d)", g_lb_camp[0].score, g_lb_camp[0].lvl + 1);
                hud_text(cx - 175, H - 82, 2.2f, lbuf, 1.0f, 0.84f, 0.24f, 0.95f);
            }
            hud_text(cx - 225, H - 56, 2.3f, "ARROWS/WASD MOVE  ENTER SELECT  ESC PAUSE", 0.78f, 0.85f, 0.92f, 0.88f);
            hud_text(cx - 245, H - 30, 2.2f, "RTX:", 0.9f, 0.7f, 0.2f, 0.9f);
            hud_text(cx - 205, H - 30, 2.2f, g_cfg.ray_tracing ? "ON" : "OFF", g_cfg.ray_tracing ? 0.25f : 0.95f, g_cfg.ray_tracing ? 1.0f : 0.35f, 0.35f, 1.0f);
            hud_text(cx - 125, H - 30, 2.2f, "GITHUB.COM/CIPHERSSON/FEF9", 0.45f, 0.88f, 1.0f, 0.92f);
        }
    } else if (g_ui_screen == 2) {
        /* Settings Screen: Video + Audio Mixer + Remappable Keybindings */
        hud_rect(0, 0, W, H, 0.01f, 0.02f, 0.04f, 0.84f);
        hud_text(cx - 140, 42, 7.0f, "SETTINGS", 1.0f, 0.48f, 0.12f, 1.0f);
        hud_rect(48, 104, cx - 72, H - 188, 0.04f, 0.06f, 0.10f, 0.85f);
        hud_rect(48, 104, cx - 72, 3, 1.0f, 0.42f, 0.10f, 0.85f);
        hud_text(68, 118, 3.0f, "VIDEO AND AUDIO", 0.28f, 0.92f, 1.0f, 1.0f);
        const char *presets[4] = { "LOW", "MEDIUM", "HIGH", "ULTRA RTX" };
        const char *vlabels[9] = { "PRESET", "RAY TRACING", "HDR BLOOM", "DEPTH SSAO", "RES SCALE", "VSYNC", "FIELD OF VIEW", "MUSIC VOL", "SFX VOL" };
        char vvals[9][32];
        snprintf(vvals[0], 32, "%s", presets[g_cfg.preset & 3]);
        snprintf(vvals[1], 32, "%s", g_cfg.ray_tracing ? "ON" : "OFF");
        snprintf(vvals[2], 32, "%s", g_cfg.bloom ? "ON" : "OFF");
        snprintf(vvals[3], 32, "%s", g_cfg.ssao ? "ON" : "OFF");
        snprintf(vvals[4], 32, "%d%%", g_cfg.res_scale);
        snprintf(vvals[5], 32, "%s", g_cfg.vsync ? "ON" : "OFF");
        snprintf(vvals[6], 32, "%d", g_cfg.fov);
        snprintf(vvals[7], 32, "%d%%", g_cfg.music_vol);
        snprintf(vvals[8], 32, "%d%%", g_cfg.sfx_vol);
        for (int i = 0; i < 9; i++) {
            int sel = (g_ui_cursor == i);
            float iy = 156.0f + (float)i * 39.0f;
            if (sel) hud_slant(60, iy - 4, cx - 96, 32, 6, 0.95f, 0.34f, 0.08f, 0.85f);
            hud_text(74, iy + 4, 2.4f, vlabels[i], 1, 1, 1, sel ? 1.0f : 0.82f);
            hud_text(cx - 190, iy + 4, 2.4f, vvals[i], sel ? 1.0f : (i >= 7 ? 1.0f : 0.28f), sel ? 1.0f : (i >= 7 ? 0.78f : 0.95f), sel ? 0.8f : (i >= 7 ? 0.22f : 0.72f), 1.0f);
        }

        hud_rect(cx + 24, 104, cx - 72, H - 188, 0.04f, 0.06f, 0.10f, 0.85f);
        hud_rect(cx + 24, 104, cx - 72, 3, 0.28f, 0.92f, 1.0f, 0.85f);
        hud_text(cx + 44, 118, 3.0f, "KEY BINDINGS", 1.0f, 0.62f, 0.16f, 1.0f);
        const char *blabels[8] = { "FORWARD", "BACKWARD", "STRAFE LEFT", "STRAFE RIGHT", "JUMP", "DASH", "GLORY KILL", "USE DOOR" };
        for (int i = 0; i < 8; i++) {
            int row = 9 + i;
            int sel = (g_ui_cursor == row);
            float iy = 158.0f + (float)i * 40.0f;
            if (sel) hud_slant(cx + 36, iy - 4, cx - 96, 32, 6, 0.95f, 0.34f, 0.08f, 0.85f);
            hud_text(cx + 50, iy + 5, 2.5f, blabels[i], 1, 1, 1, sel ? 1.0f : 0.82f);
            char kl[32];
            if (g_rebind_slot == i) snprintf(kl, sizeof(kl), "PRESS KEY...");
            else key_label(g_cfg.binds[i], kl, sizeof(kl));
            hud_text(W - 220, iy + 5, 2.5f, kl, (g_rebind_slot == i) ? 1.0f : 0.3f, (g_rebind_slot == i) ? 0.9f : 0.95f, (g_rebind_slot == i) ? 0.2f : 1.0f, 1.0f);
        }

        /* Bottom action buttons: Reset Defaults / Back */
        int s_rst = (g_ui_cursor == 17);
        int s_bck = (g_ui_cursor == 18);
        hud_slant(cx - 260, H - 70, 240, 42, 8, s_rst ? 0.95f : 0.10f, s_rst ? 0.34f : 0.12f, s_rst ? 0.08f : 0.16f, 0.92f);
        hud_text(cx - 225, H - 56, 2.6f, "RESET DEFAULTS", 1, 1, 1, 1);
        hud_slant(cx + 20, H - 70, 240, 42, 8, s_bck ? 0.95f : 0.10f, s_bck ? 0.34f : 0.12f, s_bck ? 0.08f : 0.16f, 0.92f);
        hud_text(cx + 104, H - 56, 2.8f, "BACK", 1, 1, 1, 1);
        hud_text(cx - 285, H - 22, 2.0f, "LEFT/RIGHT CHANGE VIDEO/AUDIO  ENTER REBIND KEY  ESC BACK", 0.72f, 0.80f, 0.88f, 0.85f);
    } else if (g_ui_screen == 3) {
        /* About Screen */
        hud_rect(0, 0, W, H, 0.01f, 0.02f, 0.04f, 0.86f);
        hud_rect(cx - 380, 120, 760, 460, 0.04f, 0.06f, 0.10f, 0.92f);
        hud_rect(cx - 380, 120, 760, 4, 1.0f, 0.42f, 0.10f, 0.95f);
        hud_rect(cx - 380, 576, 760, 4, 0.25f, 0.92f, 1.0f, 0.95f);
        hud_text(cx - 335, 152, 6.4f, "ABOUT FEF9_D00/\\/\\+9000!", 1.0f, 0.42f, 0.10f, 1.0f);
        hud_text(cx - 255, 224, 3.0f, "WRITTEN IN FEF9 SYSTEMS LANGUAGE", 0.95f, 0.96f, 1.0f, 1.0f);
        hud_slant(cx - 320, 276, 640, 48, 8, 0.06f, 0.12f, 0.18f, 0.92f);
        hud_text(cx - 295, 290, 2.9f, "HTTPS://GITHUB.COM/CIPHERSSON/FEF9", 0.25f, 0.95f, 1.0f, 1.0f);
        hud_slant(cx - 320, 340, 640, 48, 8, 0.14f, 0.08f, 0.04f, 0.92f);
        hud_text(cx - 295, 354, 3.2f, "HTTPS://FRANKFORRESTER.COM", 1.0f, 0.78f, 0.22f, 1.0f);
        hud_text(cx - 290, 420, 2.5f, "OPENGL 3.3 CORE PBR + REAL-TIME RAY TRACING", 0.85f, 0.90f, 0.96f, 0.92f);
        hud_text(cx - 250, 458, 2.5f, "24X24 MAZES + PROCEDURAL SPEEDRUN MODE", 0.85f, 0.90f, 0.96f, 0.92f);
        hud_text(cx - 220, 496, 2.5f, "CROSS-PLATFORM: WINDOWS AND LINUX", 0.35f, 0.98f, 0.62f, 0.95f);
        hud_text(cx - 200, 540, 2.5f, "PRESS ESC OR ENTER TO RETURN", 0.95f, 0.95f, 0.95f, 0.90f);
    } else if (g_ui_screen == 4) {
        /* Pause Menu */
        hud_rect(0, 0, W, H, 0.01f, 0.02f, 0.04f, 0.68f);
        hud_text(cx - 115, 130, 8.0f, "PAUSED", 1.0f, 0.42f, 0.10f, 1.0f);
        const char *pitems[5] = { "RESUME", "SETTINGS", "ABOUT", "MAIN MENU", "QUIT" };
        for (int i = 0; i < 5; i++) {
            int sel = (g_ui_cursor == i);
            float iy = 230.0f + (float)i * 60.0f;
            hud_slant(cx - 190, iy, 380, 46, 10, sel ? 0.95f : 0.05f, sel ? 0.32f : 0.07f, sel ? 0.06f : 0.10f, 0.90f);
            hud_text(cx - 140, iy + 14, 3.6f, pitems[i], 1, 1, 1, 1);
        }
    } else if (g_ui_screen == 6) {
        /* Classic Doom End-of-Level Intermission Tally + Local Top-5 Leaderboard (resolution-independent!) */
        float is = H / 720.0f;
        hud_rect(0, 0, W, H, 0.02f, 0.015f, 0.03f, 0.90f);
        hud_rect(cx - 500.0f * is, 62.0f * is, 1000.0f * is, 4.0f * is, 1.0f, 0.42f, 0.08f, 0.96f);
        hud_rect(cx - 500.0f * is, H - 82.0f * is, 1000.0f * is, 4.0f * is, 0.25f, 0.92f, 1.0f, 0.92f);
        snprintf(buf, sizeof(buf), "E1M%d COMPLETE", g_int_lvl + 1);
        hud_text(cx - 260.0f * is, 82.0f * is, 7.2f * is, buf, 1.0f, 0.56f, 0.12f, 1.0f);

        float p = (float)(g_int_anim_t / 1.8); if (p < 0.0f) p = 0.0f; if (p > 1.0f) p = 1.0f;
        int k_pct = (int)(((float)g_int_kills * 100.0f / (float)g_int_tot_e) * p);
        int s_pct = (g_int_sec_t > 0) ? (int)(((float)g_int_sec_f * 100.0f / (float)g_int_sec_t) * p) : 100;
        int lt = (int)(g_int_lvl_t * p);
        int pt = (int)g_int_par_t;

        /* Left panel: Doom Tally */
        hud_rect(cx - 480.0f * is, 170.0f * is, 470.0f * is, 390.0f * is, 0.05f, 0.06f, 0.09f, 0.92f);
        hud_rect(cx - 480.0f * is, 170.0f * is, 470.0f * is, 3.0f * is, 1.0f, 0.36f, 0.08f, 0.92f);
        hud_text(cx - 455.0f * is, 190.0f * is, 3.2f * is, "LEVEL TALLY", 0.28f, 0.94f, 1.0f, 1.0f);

        snprintf(buf, sizeof(buf), "%d%%", k_pct);
        hud_text(cx - 455.0f * is, 250.0f * is, 3.6f * is, "KILLS", 0.92f, 0.94f, 0.98f, 1.0f);
        hud_text(cx - 175.0f * is, 250.0f * is, 4.4f * is, buf, 1.0f, 0.34f, 0.16f, 1.0f);

        snprintf(buf, sizeof(buf), "%d%%", s_pct);
        hud_text(cx - 455.0f * is, 315.0f * is, 3.6f * is, "SECRETS", 0.92f, 0.94f, 0.98f, 1.0f);
        hud_text(cx - 175.0f * is, 315.0f * is, 4.4f * is, buf, 0.25f, 1.0f, 0.55f, 1.0f);

        snprintf(buf, sizeof(buf), "%02d:%02d", lt / 60, lt % 60);
        hud_text(cx - 455.0f * is, 380.0f * is, 3.6f * is, "TIME", 0.92f, 0.94f, 0.98f, 1.0f);
        hud_text(cx - 195.0f * is, 380.0f * is, 4.2f * is, buf, 1.0f, 0.85f, 0.26f, 1.0f);

        snprintf(buf, sizeof(buf), "%02d:%02d", pt / 60, pt % 60);
        hud_text(cx - 455.0f * is, 438.0f * is, 2.8f * is, "PAR", 0.72f, 0.76f, 0.84f, 1.0f);
        hud_text(cx - 195.0f * is, 438.0f * is, 3.2f * is, buf, 0.35f, 0.88f, 1.0f, 1.0f);

        snprintf(buf, sizeof(buf), "X%d  /  %d", g_int_max_combo, (int)(g_int_score * p));
        hud_text(cx - 455.0f * is, 495.0f * is, 2.8f * is, "COMBO / SCORE", 0.92f, 0.94f, 0.98f, 1.0f);
        hud_text(cx - 210.0f * is, 495.0f * is, 3.2f * is, buf, 1.0f, 0.84f, 0.24f, 1.0f);

        /* Right panel: Local Top-5 Leaderboard */
        hud_rect(cx + 10.0f * is, 170.0f * is, 470.0f * is, 390.0f * is, 0.05f, 0.06f, 0.09f, 0.92f);
        hud_rect(cx + 10.0f * is, 170.0f * is, 470.0f * is, 3.0f * is, 0.28f, 0.94f, 1.0f, 0.92f);
        hud_text(cx + 35.0f * is, 190.0f * is, 3.2f * is, "TOP 5 LEADERBOARD", 1.0f, 0.74f, 0.20f, 1.0f);
        if (g_lb_camp_n == 0) {
            hud_text(cx + 45.0f * is, 280.0f * is, 2.6f * is, "NO CAMPAIGN RUNS SAVED YET", 0.65f, 0.72f, 0.80f, 0.90f);
        } else {
            for (int i = 0; i < g_lb_camp_n && i < 5; i++) {
                float ry = (248.0f + (float)i * 42.0f) * is;
                const char *dn = (g_lb_camp[i].diff == 0) ? "E" : (g_lb_camp[i].diff == 1 ? "M" : (g_lb_camp[i].diff == 2 ? "H" : "I"));
                snprintf(buf, sizeof(buf), "%d.  %7d  E1M%d [%s]", i + 1, g_lb_camp[i].score, g_lb_camp[i].lvl + 1, dn);
                hud_text(cx + 35.0f * is, ry, 2.7f * is, buf, i == 0 ? 1.0f : 0.88f, i == 0 ? 0.86f : 0.92f, i == 0 ? 0.22f : 0.96f, 1.0f);
            }
        }
        if (g_lb_sr_n > 0) {
            hud_text(cx + 35.0f * is, 472.0f * is, 2.4f * is, "BEST SPEEDRUN", 0.25f, 1.0f, 0.75f, 1.0f);
            int ts = (int)g_lb_sr[0].time_s;
            snprintf(buf, sizeof(buf), "FLR %d  %02d:%02d", g_lb_sr[0].lvl, ts / 60, ts % 60);
            hud_text(cx + 35.0f * is, 506.0f * is, 2.8f * is, buf, 1.0f, 0.95f, 0.82f, 1.0f);
        }

        hud_slant(cx - 240.0f * is, H - 138.0f * is, 480.0f * is, 44.0f * is, 8.0f * is, 0.95f, 0.34f, 0.08f, 0.92f);
        hud_text(cx - 205.0f * is, H - 124.0f * is, 2.8f * is, "PRESS ENTER FOR NEXT LEVEL", 1, 1, 1, 1);
    }

    /* Flush HUD vertices */
    if (!g_hud_vao) {
        p_glGenVertexArrays(1, &g_hud_vao);
        p_glGenBuffers(1, &g_hud_vbo);
        p_glBindVertexArray(g_hud_vao);
        p_glBindBuffer(GL_ARRAY_BUFFER, g_hud_vbo);
        p_glBufferData(GL_ARRAY_BUFFER, sizeof(g_hud_verts), NULL, GL_DYNAMIC_DRAW);
        p_glEnableVertexAttribArray(0); p_glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, sizeof(HudVert), (void*)offsetof(HudVert, x));
        p_glEnableVertexAttribArray(1); p_glVertexAttribPointer(1, 4, GL_FLOAT, GL_FALSE, sizeof(HudVert), (void*)offsetof(HudVert, r));
    }
    glEnable(GL_BLEND);
    glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    p_glUseProgram(g_prog_hud);
    p_glUniform2f(p_glGetUniformLocation(g_prog_hud, "uScreen"), W, H);
    p_glBindVertexArray(g_hud_vao);
    p_glBindBuffer(GL_ARRAY_BUFFER, g_hud_vbo);
    p_glBufferSubData(GL_ARRAY_BUFFER, 0, (GLsizeiptr_hf)g_hud_cnt * sizeof(HudVert), g_hud_verts);
    glDrawArrays(GL_TRIANGLES, 0, g_hud_cnt);

    /* Textured 6-Stage Progressive Damage Face Portrait inside Center STBAR Bay */
    if (draw_face && g_prog_hud_tex && g_tex_faces && g_face_count > 0) {
        if (!g_face_vao) {
            p_glGenVertexArrays(1, &g_face_vao);
            p_glGenBuffers(1, &g_face_vbo);
            p_glBindVertexArray(g_face_vao);
            p_glBindBuffer(GL_ARRAY_BUFFER, g_face_vbo);
            p_glBufferData(GL_ARRAY_BUFFER, sizeof(float) * 24, NULL, GL_DYNAMIC_DRAW);
            p_glEnableVertexAttribArray(0); p_glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, sizeof(float) * 4, (void*)0);
            p_glEnableVertexAttribArray(1); p_glVertexAttribPointer(1, 2, GL_FLOAT, GL_FALSE, sizeof(float) * 4, (void*)(sizeof(float) * 2));
        }
        int st = face_stage;
        if (st < 0) st = 0;
        if (st >= g_face_count) st = g_face_count - 1;
        float u0 = (float)st / (float)g_face_count;
        float u1 = (float)(st + 1) / (float)g_face_count;
        float x0 = face_x, y0 = face_y, x1 = face_x + face_w, y1 = face_y + face_h;
        float fv[24] = {
            x0, y0, u0, 0.0f,
            x1, y0, u1, 0.0f,
            x1, y1, u1, 1.0f,
            x0, y0, u0, 0.0f,
            x1, y1, u1, 1.0f,
            x0, y1, u0, 1.0f
        };
        p_glUseProgram(g_prog_hud_tex);
        p_glUniform2f(p_glGetUniformLocation(g_prog_hud_tex, "uScreen"), W, H);
        p_glUniform4f(p_glGetUniformLocation(g_prog_hud_tex, "uTint"), face_tr, face_tg, face_tb, face_alpha);
        p_glUniform1i(p_glGetUniformLocation(g_prog_hud_tex, "uTex"), 0);
        p_glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, g_tex_faces);
        p_glBindVertexArray(g_face_vao);
        p_glBindBuffer(GL_ARRAY_BUFFER, g_face_vbo);
        p_glBufferSubData(GL_ARRAY_BUFFER, 0, sizeof(fv), fv);
        glDrawArrays(GL_TRIANGLES, 0, 6);

        /* God Mode glowing golden/cyan eyes overlay right over Stage 0 pupils! */
        if (eff_god && face_stage == 0) {
            float eye_sz = face_w * 0.12f;
            float exl = face_x + face_w * 0.36f - eye_sz * 0.5f;
            float exr = face_x + face_w * 0.64f - eye_sz * 0.5f;
            float ey  = face_y + face_h * 0.455f - eye_sz * 0.25f;
            g_hud_cnt = 0;
            float ep = 0.78f + 0.22f * sinf(g_time * 10.0f);
            hud_rect(exl - 2.0f, ey - 1.0f, eye_sz + 4.0f, eye_sz * 0.48f + 2.0f, 1.0f, 0.72f, 0.08f, 0.55f * ep * face_alpha);
            hud_rect(exr - 2.0f, ey - 1.0f, eye_sz + 4.0f, eye_sz * 0.48f + 2.0f, 1.0f, 0.72f, 0.08f, 0.55f * ep * face_alpha);
            hud_rect(exl, ey, eye_sz, eye_sz * 0.38f, 1.0f, 0.98f, 0.58f, 0.95f * face_alpha);
            hud_rect(exr, ey, eye_sz, eye_sz * 0.38f, 1.0f, 0.98f, 0.58f, 0.95f * face_alpha);
            p_glUseProgram(g_prog_hud);
            p_glUniform2f(p_glGetUniformLocation(g_prog_hud, "uScreen"), W, H);
            p_glBindVertexArray(g_hud_vao);
            p_glBindBuffer(GL_ARRAY_BUFFER, g_hud_vbo);
            p_glBufferSubData(GL_ARRAY_BUFFER, 0, (GLsizeiptr_hf)g_hud_cnt * sizeof(HudVert), g_hud_verts);
            glDrawArrays(GL_TRIANGLES, 0, g_hud_cnt);
        }
    }

    glDisable(GL_BLEND);
}

int hal_save_shot_id(int id);
int hal_save_screenshot(const char *path);
void hal_shutdown(void);
static int g_pending_shot_id = -1;
static int g_record_mode = 0;
int g_verify_hud = 0;
int g_verify_gp_frame = 0;
int g_verify_shot_kind = 0;
static int g_recording = 0;
static FILE *g_rec_fp = NULL;
static unsigned char *g_rec_buf = NULL;

void hal_request_shot(int id) {
    g_pending_shot_id = id;
}

int hal_is_record_mode(void) { return g_record_mode; }

void hal_record_start(void) {
    if (g_verify_hud) { printf("[VERIFY-HUD] Skipping demo_raw.bgr capture.\n"); fflush(stdout); return; }
    if (g_rec_fp) fclose(g_rec_fp);
    g_rec_fp = fopen("build/demo_raw.bgr", "wb");
    if (!g_rec_fp) { fprintf(stderr, "[REC] Failed to open build/demo_raw.bgr\n"); return; }
    if (!g_rec_buf) g_rec_buf = (unsigned char*)malloc((size_t)g_win_w * (size_t)g_win_h * 3);
    g_recording = 1;
    printf("[REC] Recording %dx%d raw frames to build/demo_raw.bgr...\n", g_win_w, g_win_h);
}

void hal_record_stop(void) {
    g_recording = 0;
    if (g_rec_fp) { fclose(g_rec_fp); g_rec_fp = NULL; }
    if (g_rec_buf) { free(g_rec_buf); g_rec_buf = NULL; }
    printf("[REC] Recording stopped.\n");
}

void hal_end_frame(void) {
    g_world_drawn_this_frame = 0;
    if (g_verify_hud && g_verify_shot_kind > 0) {
        glFinish();
        glReadBuffer(GL_BACK);
        if (g_verify_shot_kind == 1) hal_save_screenshot("build/hud_verify_healthy.bmp");
        else if (g_verify_shot_kind == 2) hal_save_screenshot("build/hud_verify_mid.bmp");
        else if (g_verify_shot_kind == 3) hal_save_screenshot("build/hud_verify_critical.bmp");
        else if (g_verify_shot_kind == 4) {
            hal_save_screenshot("build/hud_verify_intermission.bmp");
            g_verify_shot_kind = 0;
#ifdef _WIN32
            SwapBuffers(g_hdc);
#else
            glXSwapBuffers(g_xdisp, g_xwin);
#endif
            hal_shutdown();
            exit(0);
        }
        g_verify_shot_kind = 0;
    }
    if (g_pending_shot_id >= 0) {
        glFinish();
        glReadBuffer(GL_BACK);
        hal_save_shot_id(g_pending_shot_id);
        g_pending_shot_id = -1;
    }
    if (g_recording && g_rec_fp && g_rec_buf) {
        glFinish();
        glReadBuffer(GL_BACK);
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        glReadPixels(0, 0, g_win_w, g_win_h, GL_BGR, GL_UNSIGNED_BYTE, g_rec_buf);
        fwrite(g_rec_buf, 1, (size_t)g_win_w * (size_t)g_win_h * 3, g_rec_fp);
    }
#ifdef _WIN32
    SwapBuffers(g_hdc);
#else
    glXSwapBuffers(g_xdisp, g_xwin);
#endif
}

/* Save 24-bit uncompressed BMP screenshot directly from OpenGL backbuffer */
int hal_save_screenshot(const char *path) {
    int w = g_win_w, h = g_win_h;
    int row_stride = ((w * 3 + 3) & ~3);
    unsigned char *pix = (unsigned char*)calloc((size_t)row_stride * (size_t)h, 1);
    if (!pix) return 0;
    glPixelStorei(GL_PACK_ALIGNMENT, 4);
    glReadPixels(0, 0, w, h, GL_BGR, GL_UNSIGNED_BYTE, pix);

    FILE *fp = fopen(path, "wb");
    if (!fp) { free(pix); return 0; }
    uint32_t img_size = (uint32_t)row_stride * (uint32_t)h;
    uint32_t file_size = 54 + img_size;
    unsigned char hdr[54] = {0};
    hdr[0] = 'B'; hdr[1] = 'M';
    memcpy(hdr + 2, &file_size, 4);
    uint32_t off = 54, bih = 40;
    memcpy(hdr + 10, &off, 4);
    memcpy(hdr + 14, &bih, 4);
    int32_t iw = w, ih = h;
    memcpy(hdr + 18, &iw, 4);
    memcpy(hdr + 22, &ih, 4);
    uint16_t planes = 1, bpp = 24;
    memcpy(hdr + 26, &planes, 2);
    memcpy(hdr + 28, &bpp, 2);
    memcpy(hdr + 34, &img_size, 4);
    fwrite(hdr, 1, 54, fp);
    fwrite(pix, 1, img_size, fp);
    fclose(fp);
    free(pix);
    printf("[HELLFORGE] Saved screenshot: %s (%dx%d)\n", path, w, h);
    return 1;
}

int hal_save_shot_id(int id) {
    char path[128];
    if (id == 0) snprintf(path, sizeof(path), "build/shot_1_splash_powerup.bmp");
    else if (id == 1) snprintf(path, sizeof(path), "build/shot_2_splash_fade_mid.bmp");
    else if (id == 2) snprintf(path, sizeof(path), "build/shot_3_splash_full.bmp");
    else snprintf(path, sizeof(path), "build/shot_4_title_full.bmp");
    return hal_save_screenshot(path);
}

int hal_is_screenshot_mode(void) { return g_screenshot_mode; }
int hal_get_keys(void) { return g_keys_mask; }
double hal_get_mouse_dx(void) { return g_mouse_dx; }
double hal_get_mouse_dy(void) { return g_mouse_dy; }

double hal_poll_frame(void) {
    g_mouse_dx = 0.0;
    g_mouse_dy = 0.0;
#ifdef _WIN32
    MSG msg;
    while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageA(&msg);
    }
    if (g_should_close) return -1.0;

    if (g_ui_screen != 0 && g_mouse_locked) {
        g_mouse_locked = 0;
        ShowCursor(TRUE);
    }
    if (g_mouse_locked && g_ui_screen == 0 && !g_screenshot_mode && GetForegroundWindow() == g_hwnd) {
        POINT p, center;
        RECT rc;
        GetClientRect(g_hwnd, &rc);
        center.x = (rc.right - rc.left) / 2;
        center.y = (rc.bottom - rc.top) / 2;
        POINT c_screen = center;
        ClientToScreen(g_hwnd, &c_screen);
        GetCursorPos(&p);
        g_mouse_dx = (double)(p.x - c_screen.x);
        g_mouse_dy = (double)(p.y - c_screen.y);
        SetCursorPos(c_screen.x, c_screen.y);
    }

    LARGE_INTEGER now;
    QueryPerformanceCounter(&now);
    double dt = (double)(now.QuadPart - g_qpc_last.QuadPart) / (double)g_qpc_freq.QuadPart;
    g_qpc_last = now;
#else
    while (XPending(g_xdisp) > 0) {
        XEvent ev;
        XNextEvent(g_xdisp, &ev);
        if (ev.type == ClientMessage && (Atom)ev.xclient.data.l[0] == g_wm_delete) g_should_close = 1;
        else if (ev.type == ConfigureNotify) {
            g_win_w = ev.xconfigure.width; if (g_win_w < 160) g_win_w = 160;
            g_win_h = ev.xconfigure.height; if (g_win_h < 120) g_win_h = 120;
        }
        else if (ev.type == KeyPress) linux_update_key(XLookupKeysym(&ev.xkey, 0), 1);
        else if (ev.type == KeyRelease) linux_update_key(XLookupKeysym(&ev.xkey, 0), 0);
        else if (ev.type == ButtonPress && ev.xbutton.button == Button1) g_keys_mask |= KEY_FIRE;
        else if (ev.type == ButtonRelease && ev.xbutton.button == Button1) g_keys_mask &= ~KEY_FIRE;
        else if (ev.type == MotionNotify) {
            if (g_mouse_init) {
                g_mouse_dx += (double)(ev.xmotion.x - g_mouse_last_x);
                g_mouse_dy += (double)(ev.xmotion.y - g_mouse_last_y);
            }
            g_mouse_last_x = ev.xmotion.x;
            g_mouse_last_y = ev.xmotion.y;
            g_mouse_init = 1;
        }
    }
    if (g_should_close) return -1.0;
    double now = linux_now();
    double dt = now - g_last_time_linux;
    g_last_time_linux = now;
#endif
    if (dt < 0.001) dt = 0.001;
    if (dt > 0.05)  dt = 0.05;
    return dt;
}

/* =========================================================================
 * Init / Shutdown
 * ========================================================================= */
static int check_screenshot_argv(void) {
#ifdef _WIN32
    const char *cmd = GetCommandLineA();
    if (cmd && strstr(cmd, "--screenshot") != NULL) return 1;
#else
    FILE *fp = fopen("/proc/self/cmdline", "rb");
    if (fp) {
        char buf[1024];
        size_t n = fread(buf, 1, sizeof(buf) - 1, fp);
        fclose(fp);
        buf[n] = 0;
        for (size_t i = 0; i < n; i++) {
            if (strcmp(buf + i, "--screenshot") == 0) return 1;
            i += strlen(buf + i);
        }
    }
#endif
    return 0;
}

static int check_record_argv(void) {
#ifdef _WIN32
    const char *cmd = GetCommandLineA();
    if (cmd && strstr(cmd, "--record") != NULL) return 1;
#else
    FILE *fp = fopen("/proc/self/cmdline", "rb");
    if (fp) {
        char buf[1024];
        size_t n = fread(buf, 1, sizeof(buf) - 1, fp);
        fclose(fp);
        buf[n] = 0;
        for (size_t i = 0; i < n; i++) {
            if (strcmp(buf + i, "--record") == 0) return 1;
            i += strlen(buf + i);
        }
    }
#endif
    return 0;
}

static int check_verify_hud_argv(void) {
#ifdef _WIN32
    const char *cmd = GetCommandLineA();
    if (cmd && strstr(cmd, "--verify-hud") != NULL) return 1;
#else
    FILE *fp = fopen("/proc/self/cmdline", "rb");
    if (fp) {
        char buf[1024];
        size_t n = fread(buf, 1, sizeof(buf) - 1, fp);
        fclose(fp);
        buf[n] = 0;
        for (size_t i = 0; i < n; i++) {
            if (strcmp(buf + i, "--verify-hud") == 0) return 1;
            i += strlen(buf + i);
        }
    }
#endif
    return 0;
}

int hal_init(int width, int height, int screenshot_mode) {
    cfg_init();
    g_screenshot_mode = screenshot_mode || check_screenshot_argv();
    g_verify_hud = check_verify_hud_argv();
    g_record_mode = check_record_argv() || g_verify_hud;
    if (g_record_mode && !g_verify_hud) {
        g_win_w = 800;
        g_win_h = 450;
        g_cfg.res_scale = 100;
        g_cfg.ray_tracing = 1;
        g_cfg.bloom = 1;
        g_cfg.ssao = 1;
    } else {
        g_win_w = width > 0 ? width : 1280;
        g_win_h = height > 0 ? height : 720;
    }
    g_should_close = 0;
    g_keys_mask = 0;

#ifdef _WIN32
    WNDCLASSA wc;
    memset(&wc, 0, sizeof(wc));
    wc.style = CS_OWNDC;
    wc.lpfnWndProc = hf_wndproc;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "HellforgeFEF9";
    wc.hIcon = LoadIconA(wc.hInstance, MAKEINTRESOURCEA(1));
    wc.hCursor = LoadCursor(NULL, IDC_ARROW);
    RegisterClassA(&wc);

    RECT wr = { 0, 0, g_win_w, g_win_h };
    DWORD style = WS_OVERLAPPEDWINDOW;
    AdjustWindowRect(&wr, style, FALSE);
    g_hwnd = CreateWindowA("HellforgeFEF9", "FEF9_D00/\\/\\+9000! // Built on FEF9",
                           style | WS_VISIBLE,
                           CW_USEDEFAULT, CW_USEDEFAULT,
                           wr.right - wr.left, wr.bottom - wr.top,
                           NULL, NULL, wc.hInstance, NULL);
    if (!g_hwnd) { fprintf(stderr, "[WIN] CreateWindow failed\n"); return -1; }
    {
        HICON hBig = (HICON)LoadImageA(wc.hInstance, MAKEINTRESOURCEA(1), IMAGE_ICON, 32, 32, LR_DEFAULTCOLOR);
        HICON hSmall = (HICON)LoadImageA(wc.hInstance, MAKEINTRESOURCEA(1), IMAGE_ICON, 16, 16, LR_DEFAULTCOLOR);
        if (hBig) SendMessageA(g_hwnd, WM_SETICON, ICON_BIG, (LPARAM)hBig);
        if (hSmall) SendMessageA(g_hwnd, WM_SETICON, ICON_SMALL, (LPARAM)hSmall);
    }
    g_hdc = GetDC(g_hwnd);

    PIXELFORMATDESCRIPTOR pfd;
    memset(&pfd, 0, sizeof(pfd));
    pfd.nSize = sizeof(pfd);
    pfd.nVersion = 1;
    pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    pfd.iPixelType = PFD_TYPE_RGBA;
    pfd.cColorBits = 32;
    pfd.cDepthBits = 24;
    pfd.cStencilBits = 8;
    pfd.iLayerType = PFD_MAIN_PLANE;
    int pf = ChoosePixelFormat(g_hdc, &pfd);
    SetPixelFormat(g_hdc, pf, &pfd);

    /* Create dummy context to load wglCreateContextAttribsARB */
    HGLRC tmp = wglCreateContext(g_hdc);
    wglMakeCurrent(g_hdc, tmp);
    PFN_wglCreateContextAttribsARB createAttribs =
        (PFN_wglCreateContextAttribsARB)wglGetProcAddress("wglCreateContextAttribsARB");
    if (createAttribs) {
        int attribs[] = {
            WGL_CONTEXT_MAJOR_VERSION_ARB, 3,
            WGL_CONTEXT_MINOR_VERSION_ARB, 3,
            WGL_CONTEXT_PROFILE_MASK_ARB,  WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
            0
        };
        g_hglrc = createAttribs(g_hdc, NULL, attribs);
        if (g_hglrc) {
            wglMakeCurrent(NULL, NULL);
            wglDeleteContext(tmp);
            wglMakeCurrent(g_hdc, g_hglrc);
        } else {
            g_hglrc = tmp;
        }
    } else {
        g_hglrc = tmp;
    }

    PFN_wglSwapIntervalEXT swapInterval = (PFN_wglSwapIntervalEXT)wglGetProcAddress("wglSwapIntervalEXT");
    if (swapInterval) swapInterval((g_screenshot_mode || g_record_mode) ? 0 : 1);

    QueryPerformanceFrequency(&g_qpc_freq);
    QueryPerformanceCounter(&g_qpc_last);
#else
    g_xdisp = XOpenDisplay(NULL);
    if (!g_xdisp) { fprintf(stderr, "[X11] Cannot open display\n"); return -1; }
    int screen = DefaultScreen(g_xdisp);
    int fb_attrs[] = {
        GLX_RENDER_TYPE, GLX_RGBA_BIT, GLX_DRAWABLE_TYPE, GLX_WINDOW_BIT,
        GLX_DOUBLEBUFFER, True, GLX_RED_SIZE, 8, GLX_GREEN_SIZE, 8,
        GLX_BLUE_SIZE, 8, GLX_DEPTH_SIZE, 24, None
    };
    int nfb = 0;
    GLXFBConfig *fbc = glXChooseFBConfig(g_xdisp, screen, fb_attrs, &nfb);
    if (!fbc || nfb < 1) { fprintf(stderr, "[GLX] No FBConfig\n"); return -1; }
    XVisualInfo *vi = glXGetVisualFromFBConfig(g_xdisp, fbc[0]);
    XSetWindowAttributes swa;
    memset(&swa, 0, sizeof(swa));
    swa.colormap = XCreateColormap(g_xdisp, RootWindow(g_xdisp, screen), vi->visual, AllocNone);
    swa.event_mask = ExposureMask | KeyPressMask | KeyReleaseMask | ButtonPressMask | ButtonReleaseMask | PointerMotionMask | StructureNotifyMask;
    g_xwin = XCreateWindow(g_xdisp, RootWindow(g_xdisp, screen), 0, 0, (unsigned)g_win_w, (unsigned)g_win_h,
                           0, vi->depth, InputOutput, vi->visual, CWColormap | CWEventMask, &swa);
    XStoreName(g_xdisp, g_xwin, "FEF9_D00/\\/\\+9000! // Built on FEF9");
    g_wm_delete = XInternAtom(g_xdisp, "WM_DELETE_WINDOW", False);
    XSetWMProtocols(g_xdisp, g_xwin, &g_wm_delete, 1);
    XMapWindow(g_xdisp, g_xwin);

    PFN_glXCreateContextAttribsARB createCtx = (PFN_glXCreateContextAttribsARB)glXGetProcAddressARB((const GLubyte*)"glXCreateContextAttribsARB");
    if (createCtx) {
        int attribs[] = {
            GLX_CONTEXT_MAJOR_VERSION_ARB, 3,
            GLX_CONTEXT_MINOR_VERSION_ARB, 3,
            GLX_CONTEXT_PROFILE_MASK_ARB,  GLX_CONTEXT_CORE_PROFILE_BIT_ARB,
            None
        };
        g_glx = createCtx(g_xdisp, fbc[0], NULL, True, attribs);
    }
    if (!g_glx) g_glx = glXCreateContext(g_xdisp, vi, NULL, True);
    glXMakeCurrent(g_xdisp, g_xwin, g_glx);
    XFree(vi);
    XFree(fbc);
    g_last_time_linux = linux_now();
#endif

    if (!hf_load_gl()) return -2;

    printf("[HELLFORGE] GPU: %s | GL: %s\n",
           (const char*)glGetString(GL_RENDERER),
           (const char*)glGetString(GL_VERSION));

    p_glGenVertexArrays(1, &g_fsq_vao);
    g_prog_pbr    = link_program(PBR_VS, PBR_FS, "PBR");
    g_prog_emit   = link_program(EMIT_VS, EMIT_FS, "EMIT");
    g_prog_bright = link_program(FSQ_VS, BRIGHT_FS, "BRIGHT");
    g_prog_blur   = link_program(FSQ_VS, BLUR_FS, "BLUR");
    g_prog_comp   = link_program(FSQ_VS, COMP_FS, "COMP");
    g_prog_hud     = link_program(HUD_VS, HUD_FS, "HUD");
    g_prog_hud_tex = link_program(HUD_TEX_VS, HUD_TEX_FS, "HUD_TEX");

    build_pbr_atlas();
    load_face_atlas();
    build_primitives();
    int rw = (g_win_w * g_cfg.res_scale) / 100; if (rw < 160) rw = 160;
    int rh = (g_win_h * g_cfg.res_scale) / 100; if (rh < 120) rh = 120;
    ensure_fbos(rw, rh);
    if (!g_screenshot_mode && !g_record_mode) {
        audio_init();
        bgm_init();
        bgm_set_track(1, 0);
    }

    return 0;
}

void hal_shutdown(void) {
    bgm_shutdown();
    audio_shutdown();
    if (g_tex_faces) { glDeleteTextures(1, &g_tex_faces); g_tex_faces = 0; }
    if (g_face_vao) { p_glDeleteVertexArrays(1, &g_face_vao); g_face_vao = 0; }
    if (g_face_vbo) { p_glDeleteBuffers(1, &g_face_vbo); g_face_vbo = 0; }
    destroy_fbos();
#ifdef _WIN32
    if (g_mouse_locked) { ShowCursor(TRUE); g_mouse_locked = 0; }
    if (g_hglrc) { wglMakeCurrent(NULL, NULL); wglDeleteContext(g_hglrc); g_hglrc = NULL; }
    if (g_hdc && g_hwnd) { ReleaseDC(g_hwnd, g_hdc); g_hdc = NULL; }
    if (g_hwnd) { DestroyWindow(g_hwnd); g_hwnd = NULL; }
#else
    if (g_glx && g_xdisp) { glXMakeCurrent(g_xdisp, None, NULL); glXDestroyContext(g_xdisp, g_glx); g_glx = NULL; }
    if (g_xwin && g_xdisp) { XDestroyWindow(g_xdisp, g_xwin); g_xwin = 0; }
    if (g_xdisp) { XCloseDisplay(g_xdisp); g_xdisp = NULL; }
#endif
}
