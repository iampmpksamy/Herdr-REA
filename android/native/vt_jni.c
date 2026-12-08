// OpTermix Android (M10): libghostty-vt behind JNI. S0: plain-text screen of a byte stream.
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include <ghostty/vt.h>

// Feed `len` bytes into a cols x rows terminal; return its screen as plain text (malloc'd).
int optermix_vt_plain(const uint8_t* in, size_t len, uint16_t cols, uint16_t rows, char** out, size_t* out_len) {
  GhosttyTerminal t = NULL;
  if (ghostty_terminal_new(NULL, &t, cols, rows) != GHOSTTY_SUCCESS) return -1;
  ghostty_terminal_vt_write(t, in, len);
  GhosttyFormatterTerminalOptions o; memset(&o, 0, sizeof o);
  o.size = sizeof o; o.emit = GHOSTTY_FORMATTER_FORMAT_PLAIN; o.trim = true;
  GhosttyFormatter f = NULL;
  if (ghostty_formatter_terminal_new(NULL, &f, t, o) != GHOSTTY_SUCCESS) { ghostty_terminal_free(t); return -2; }
  uint8_t* p = NULL; size_t n = 0;
  int rc = ghostty_formatter_format_alloc(f, NULL, &p, &n) == GHOSTTY_SUCCESS ? 0 : -3;
  if (rc == 0) { *out = malloc(n + 1); memcpy(*out, p, n); (*out)[n] = 0; *out_len = n; ghostty_free(NULL, p, n); }
  ghostty_formatter_free(f); ghostty_terminal_free(t);
  return rc;
}

#ifndef OPT_MAIN
#include <jni.h>
JNIEXPORT jstring JNICALL Java_com_optermix_vt_Native_plainText(JNIEnv* env, jclass cls, jbyteArray input, jint cols, jint rows) {
  jsize len = (*env)->GetArrayLength(env, input);
  jbyte* bytes = (*env)->GetByteArrayElements(env, input, NULL);
  char* out = NULL; size_t n = 0;
  int rc = optermix_vt_plain((const uint8_t*)bytes, (size_t)len, (uint16_t)cols, (uint16_t)rows, &out, &n);
  (*env)->ReleaseByteArrayElements(env, input, bytes, JNI_ABORT);
  if (rc != 0) return NULL;
  jstring s = (*env)->NewStringUTF(env, out);
  free(out);
  return s;
}
#else
#include <stdio.h>
int main(void) {
  const char* in = "hello \x1b[1;32mOpTermix\x1b[0m\r\nline 2\x1b[2;3HX";
  char* out = NULL; size_t n = 0;
  int rc = optermix_vt_plain((const uint8_t*)in, strlen(in), 40, 5, &out, &n);
  printf("rc=%d\n---\n%s\n---\n", rc, out ? out : "");
  return rc;
}
#endif
