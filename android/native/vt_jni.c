// OpTermix Android (M10): libghostty-vt behind JNI. A terminal the app feeds with the bytes of a
// rea-terminal.v2 stream and reads back as its screen (plain text; styles come with S8).
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include <ghostty/vt.h>

typedef struct {
  GhosttyTerminal term;
} Vt;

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

// The screen as plain text (malloc'd, NUL-terminated); rows separated by '\n'.
int optermix_vt_text(Vt* v, char** out, size_t* out_len) {
  if (!v) return -1;
  GhosttyFormatterTerminalOptions o; memset(&o, 0, sizeof o);
  o.size = sizeof o; o.emit = GHOSTTY_FORMATTER_FORMAT_PLAIN; o.trim = true;
  GhosttyFormatter f = NULL;
  if (ghostty_formatter_terminal_new(NULL, &f, v->term, o) != GHOSTTY_SUCCESS) return -2;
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
JNIEXPORT jbyteArray JNICALL FN(text)(JNIEnv* env, jclass cls, jlong h) {
  char* out = NULL; size_t n = 0;
  if (optermix_vt_text((Vt*)(intptr_t)h, &out, &n) != 0) return NULL;
  jbyteArray a = (*env)->NewByteArray(env, (jsize)n);
  if (a) (*env)->SetByteArrayRegion(env, a, 0, (jsize)n, (const jbyte*)out);
  free(out);
  return a;
}
#else
#include <stdio.h>
int main(void) {
  Vt* v = optermix_vt_new(40, 5);
  const char* a = "hello \x1b[1;32mOpTermix\x1b[0m\r\nline 2";
  const char* b = "\x1b[2;3HX \xf0\x9f\x98\x80";
  optermix_vt_write(v, (const uint8_t*)a, strlen(a));
  optermix_vt_write(v, (const uint8_t*)b, strlen(b));
  char* out = NULL; size_t n = 0;
  int rc = optermix_vt_text(v, &out, &n);
  printf("rc=%d\n---\n%s\n---\n", rc, out ? out : "");
  free(out);
  rc |= optermix_vt_resize(v, 20, 3);
  optermix_vt_free(v);
  return rc;
}
#endif
