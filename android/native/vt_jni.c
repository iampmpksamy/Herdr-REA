// OpTermix Android (M10): libghostty-vt behind JNI. A terminal the app feeds with the bytes of a
// rea-terminal.v2 stream and reads back as its screen (plain text; styles come with S8).
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include <ghostty/vt.h>

typedef struct {
  GhosttyTerminal term;
} Vt;

// ghostty_formatter_terminal_new takes its options by value, and on 32-bit ARM the library (built
// by Zig) and a C compiler disagree on where such a structure travels. vt_abi.zig makes that call;
// here the options go by address, which every compiler does the same way.
GhosttyResult optermix_formatter_new(GhosttyFormatter* formatter, GhosttyTerminal terminal, const GhosttyFormatterTerminalOptions* options);

Vt* optermix_vt_new(uint16_t cols, uint16_t rows) {
  Vt* v = calloc(1, sizeof(Vt));
  if (!v) return NULL;
  if (ghostty_terminal_new(NULL, &v->term, cols, rows) != GHOSTTY_SUCCESS) { free(v); return NULL; }
  return v;
}

void optermix_vt_free(Vt* v) {
  if (!v) return;
  ghostty_terminal_free(v->term);
  free(v);
}

void optermix_vt_write(Vt* v, const uint8_t* in, size_t len) {
  if (v && len) ghostty_terminal_vt_write(v->term, in, len);
}

int optermix_vt_resize(Vt* v, uint16_t cols, uint16_t rows) {
  return v && ghostty_terminal_resize(v->term, cols, rows, 0, 0) == GHOSTTY_SUCCESS ? 0 : -1;
}

// The screen (malloc'd, NUL-terminated). styled = 0: plain text, rows separated by '\n'.
// styled = 1: the same text with SGR sequences (CSI ... m) for colours and styles, rows separated
// by "\r\n"; no other escape sequence is emitted (every "extra" is off).
int optermix_vt_text(Vt* v, int styled, char** out, size_t* out_len) {
  if (!v) return -1;
  GhosttyFormatterTerminalOptions o; memset(&o, 0, sizeof o);
  o.size = sizeof o; o.emit = styled ? GHOSTTY_FORMATTER_FORMAT_VT : GHOSTTY_FORMATTER_FORMAT_PLAIN; o.trim = true;
  o.extra.size = sizeof o.extra; o.extra.screen.size = sizeof o.extra.screen;
  GhosttyFormatter f = NULL;
  if (optermix_formatter_new(&f, v->term, &o) != GHOSTTY_SUCCESS) return -2;
  uint8_t* p = NULL; size_t n = 0;
  int rc = ghostty_formatter_format_alloc(f, NULL, &p, &n) == GHOSTTY_SUCCESS ? 0 : -3;
  if (rc == 0) {
    *out = malloc(n + 1);
    if (*out) { memcpy(*out, p, n); (*out)[n] = 0; *out_len = n; } else rc = -4;
    ghostty_free(NULL, p, n);
  }
  ghostty_formatter_free(f);
  return rc;
}

// The cursor: column and row (from 0) in the low and high 16 bits, bit 32 set when it is visible;
// -1 on error.
int64_t optermix_vt_cursor(Vt* v) {
  if (!v) return -1;
  uint16_t x = 0, y = 0; bool visible = true;
  if (ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_CURSOR_X, &x) != GHOSTTY_SUCCESS) return -1;
  if (ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_CURSOR_Y, &y) != GHOSTTY_SUCCESS) return -1;
  ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE, &visible);
  return (int64_t)x | ((int64_t)y << 16) | ((int64_t)(visible ? 1 : 0) << 32);
}

// One terminal mode (DEC private unless `ansi`): 1 set, 0 reset, -1 unknown.
int optermix_vt_mode(Vt* v, uint16_t value, int ansi) {
  if (!v) return -1;
  GhosttyTerminalModeConfig m = { .mode = ghostty_mode_new(value, ansi != 0), .value = false };
  if (ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_MODE, &m) != GHOSTTY_SUCCESS) return -1;
  return m.value ? 1 : 0;
}

#ifndef OPT_MAIN
#include <jni.h>
#define FN(name) Java_com_optermix_vt_Native_##name

JNIEXPORT jlong JNICALL FN(create)(JNIEnv* env, jclass cls, jint cols, jint rows) {
  if (cols < 1 || cols > 1000 || rows < 1 || rows > 1000) return 0;
  return (jlong)(intptr_t)optermix_vt_new((uint16_t)cols, (uint16_t)rows);
}

JNIEXPORT void JNICALL FN(destroy)(JNIEnv* env, jclass cls, jlong h) {
  optermix_vt_free((Vt*)(intptr_t)h);
}

JNIEXPORT void JNICALL FN(write)(JNIEnv* env, jclass cls, jlong h, jbyteArray input) {
  if (!h || !input) return;
  jsize len = (*env)->GetArrayLength(env, input);
  jbyte* bytes = (*env)->GetByteArrayElements(env, input, NULL);
  if (!bytes) return;
  optermix_vt_write((Vt*)(intptr_t)h, (const uint8_t*)bytes, (size_t)len);
  (*env)->ReleaseByteArrayElements(env, input, bytes, JNI_ABORT);
}

JNIEXPORT jboolean JNICALL FN(resize)(JNIEnv* env, jclass cls, jlong h, jint cols, jint rows) {
  if (!h || cols < 1 || cols > 1000 || rows < 1 || rows > 1000) return JNI_FALSE;
  return optermix_vt_resize((Vt*)(intptr_t)h, (uint16_t)cols, (uint16_t)rows) == 0 ? JNI_TRUE : JNI_FALSE;
}

// The screen as UTF-8 bytes (Java's modified UTF-8 would mangle characters outside the BMP).
JNIEXPORT jlong JNICALL FN(cursor)(JNIEnv* env, jclass cls, jlong h) {
  return (jlong)optermix_vt_cursor((Vt*)(intptr_t)h);
}

JNIEXPORT jint JNICALL FN(mode)(JNIEnv* env, jclass cls, jlong h, jint value, jboolean ansi) {
  if (value < 0 || value > 0x7fff) return -1;
  return (jint)optermix_vt_mode((Vt*)(intptr_t)h, (uint16_t)value, ansi ? 1 : 0);
}

JNIEXPORT jbyteArray JNICALL FN(text)(JNIEnv* env, jclass cls, jlong h, jboolean styled) {
  char* out = NULL; size_t n = 0;
  if (optermix_vt_text((Vt*)(intptr_t)h, styled ? 1 : 0, &out, &n) != 0) return NULL;
  jbyteArray a = (*env)->NewByteArray(env, (jsize)n);
  if (a) (*env)->SetByteArrayRegion(env, a, 0, (jsize)n, (const jbyte*)out);
  free(out);
  return a;
}
#else
// The same code as a program (cc -DOPT_MAIN): it checks the screen it reads back and exits with 0
// only when every answer is the expected one. Run it on a device of each ABI (see selftest.sh).
#include <stdio.h>
static int same(const char* what, const char* got, const char* want) {
  if (got && strcmp(got, want) == 0) return 0;
  printf("WRONG %s:\n---\n%s\n--- expected:\n%s\n---\n", what, got ? got : "(none)", want);
  return 1;
}
int main(void) {
  Vt* v = optermix_vt_new(40, 5);
  if (!v) { printf("no terminal\n"); return 1; }
  const char* a = "hello \x1b[1;32mOpTermix\x1b[0m\r\nline 2";
  const char* b = "\x1b[2;3HX \xf0\x9f\x98\x80";
  optermix_vt_write(v, (const uint8_t*)a, strlen(a));
  optermix_vt_write(v, (const uint8_t*)b, strlen(b));
  int bad = 0;
  char* out = NULL; size_t n = 0;
  int rc = optermix_vt_text(v, 0, &out, &n);
  // Plain: no escape sequence, rows separated by a line feed, nothing after the last character.
  bad |= rc != 0 || same("plain text", out, "hello OpTermix\nliX \xf0\x9f\x98\x80");
  free(out); out = NULL;
  rc = optermix_vt_text(v, 1, &out, &n);
  // Styled: the same characters with SGR sequences only (bold green around the name), rows separated by CR LF.
  bad |= rc != 0 || !out || !strstr(out, "OpTermix") || !strstr(out, "\x1b[") || !strstr(out, "\r\n") || strstr(out, "<div") != NULL;
  if (rc != 0 || !out || strstr(out, "<div")) printf("WRONG styled text (rc %d)\n", rc);
  free(out);
  int64_t c = optermix_vt_cursor(v);
  printf("cursor=%d,%d visible=%d\n", (int)(c & 0xffff), (int)((c >> 16) & 0xffff), (int)(c >> 32));
  bad |= (c & 0xffff) != 6 || ((c >> 16) & 0xffff) != 1 || (c >> 32) != 1;
  // DECCKM (application cursor keys): reset at first, set by CSI ? 1 h.
  int before = optermix_vt_mode(v, 1, 0);
  optermix_vt_write(v, (const uint8_t*)"\x1b[?1h", 5);
  printf("decckm %d -> %d\n", before, optermix_vt_mode(v, 1, 0));
  bad |= !(before == 0 && optermix_vt_mode(v, 1, 0) == 1);
  bad |= optermix_vt_resize(v, 20, 3) != 0;
  optermix_vt_free(v);
  printf(bad ? "SELFTEST FAILED\n" : "selftest ok\n");
  return bad;
}
#endif
