#!/usr/bin/env python3
"""OpTermix for Android: the list of third-party software inside the app.

Writes android/app/src/main/assets/third-party-notices.txt (shown in the app under Settings >
About > Open-source licences) from what the release build really contains:

    cd android && ./gradlew -q :app:dependencies --configuration releaseRuntimeClasspath > deps.txt
    python3 scripts/android-notices.py android/deps.txt          # writes the file
    python3 scripts/android-notices.py android/deps.txt --check  # exits 1 if the file is out of date

A library's licence is read from its published POM in the Gradle cache; for the few that publish
none there, from the table below. A library this script cannot place stops it: nothing is guessed.
"""
import glob, os, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "android/app/src/main/assets/third-party-notices.txt"
CACHE = pathlib.Path(os.environ.get("GRADLE_USER_HOME", pathlib.Path.home() / ".gradle")) / "caches/modules-2/files-2.1"

APACHE, MIT, BSD3 = "Apache License 2.0", "MIT License", "BSD 3-Clause License"
# What a POM calls its licence.
POM_NAMES = {"the apache software license, version 2.0": APACHE, "apache-2.0": APACHE, "apache 2.0": APACHE, "apache license, version 2.0": APACHE,
             "the apache license, version 2.0": APACHE, "mit": MIT, "the mit license": MIT, "mit license": MIT, "bsd-3-clause": BSD3}
# Every group of libraries the app contains, with its licence (read from each project's own
# pages). A POM in the Gradle cache that names a licence must agree; a cache that holds no POM
# for a library (Gradle may read its module file instead) changes nothing.
BY_GROUP = {"androidx.": APACHE, "com.google.auto.value": APACHE, "com.google.code.findbugs": APACHE, "com.google.code.gson": APACHE,
            "com.google.crypto.tink": APACHE, "com.google.dagger": APACHE, "com.google.errorprone": APACHE, "com.google.guava": APACHE,
            "com.google.j2objc": APACHE, "com.google.zxing": APACHE, "com.squareup.okhttp3": APACHE, "com.squareup.okio": APACHE,
            "jakarta.inject": APACHE, "javax.inject": APACHE, "org.checkerframework": MIT, "org.jetbrains": APACHE, "org.jspecify": APACHE}
# CameraX's camera-core also names BSD-3-Clause (the libyuv code in its native library): listed
# on its own below, with the Protocol Buffers classes that tink-android carries inside its jar.
ALSO = {"androidx.camera": {BSD3}}
INSIDE = [("libyuv, inside androidx.camera:camera-core", "Copyright 2011 The LibYuv Project Authors. All rights reserved.", "Google"),
          ("Protocol Buffers, inside com.google.crypto.tink:tink-android", "Copyright 2008 Google Inc. All rights reserved.", "Google Inc.")]


def dependencies(text):
    deps = {}
    for g, a, v, v2 in re.findall(r"[+\\]--- ([\w.\-]+):([\w.\-]+):([^\s(]+)(?: -> ([^\s(]+))?", text):
        deps[(g, a)] = v2 or v
    for g, a, v in re.findall(r"[+\\]--- ([\w.\-]+):([\w.\-]+) -> ([^\s(]+)", text):
        deps.setdefault((g, a), v)
    if len(deps) < 20:
        sys.exit("android-notices: that is not the output of `gradlew :app:dependencies` (too few libraries)")
    return deps


def licences(g, a, v):
    known = {lic for prefix, lic in BY_GROUP.items() if g == prefix or g.startswith(prefix.rstrip(".") + ".")}
    if not known:
        sys.exit(f"android-notices: no licence known for {g}:{a}:{v}: read its project page and add its group to BY_GROUP")
    for pom in glob.glob(str(CACHE / g / a / v / "*" / "*.pom")):
        m = re.search(r"<licenses>(.*?)</licenses>", open(pom, errors="replace").read(), re.S)
        for name in re.findall(r"<name>\s*(.*?)\s*</name>", m.group(1)) if m else []:
            if name.lower() not in POM_NAMES:
                sys.exit(f"android-notices: {g}:{a}:{v} names a licence this script does not know: {name!r}")
            if POM_NAMES[name.lower()] not in known | ALSO.get(g, set()):
                sys.exit(f"android-notices: {g}:{a}:{v} says {name!r}, the table says {sorted(known)}: correct the table")
    return known


# META-INF/LICENSE.txt of org.checkerframework:checker-qual, as it is in the jar.
CHECKER_TEXT = """Checker Framework qualifiers
Copyright 2004-present by the Checker Framework developers

MIT License:

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE."""


BSD3_TEXT = """Redistribution and use in source and binary forms, with or without modification, are permitted
provided that the following conditions are met:

    * Redistributions of source code must retain the above copyright notice, this list of
      conditions and the following disclaimer.
    * Redistributions in binary form must reproduce the above copyright notice, this list of
      conditions and the following disclaimer in the documentation and/or other materials provided
      with the distribution.
    * Neither the name of {who} nor the names of its contributors may be used to endorse or
      promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND
FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER
IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT
OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 1:
        sys.exit(__doc__)
    deps = dependencies(pathlib.Path(args[0]).read_text())
    by = {APACHE: [], MIT: [], BSD3: []}
    for (g, a), v in sorted(deps.items()):
        for lic in sorted(licences(g, a, v)):
            by[lic].append(f"{g}:{a} {v}")
    checker_text = CHECKER_TEXT if ("org.checkerframework", "checker-qual") in deps else None
    inside = [x for x in INSIDE if any(f"{g}:{a}" in x[0] for (g, a) in deps)]
    ghostty = (ROOT / "vendor/ghostty/LICENSE").read_text().strip()
    apache = (ROOT / "LICENSE").read_text().strip()
    if "Apache License" not in apache[:200] or "TERMS AND CONDITIONS" not in apache:
        sys.exit("android-notices: LICENSE is not the Apache License 2.0 text")
    out = ["OpTermix for Android: third-party software", "",
           "OpTermix itself is licensed under the Apache License 2.0. This app also contains the software",
           "below, each under the licence named. The licence texts follow the lists.", "",
           "Its terminal engine", "", "  libghostty-vt, built from Ghostty (MIT License)", "",
           f"{APACHE} ({len(by[APACHE])} libraries)", ""] + [f"  {x}" for x in by[APACHE]] + ["",
           f"{MIT} ({len(by[MIT])})", ""] + [f"  {x}" for x in by[MIT]] + ["",
           BSD3, ""] + [line for what, who, _ in inside for line in (f"  {what}", f"  {who}", "")] + [
           "=" * 72, "Ghostty (libghostty-vt)", "=" * 72, "", ghostty, ""]
    if checker_text:
        out += ["=" * 72, "Checker Framework qualifiers (checker-qual)", "=" * 72, "", checker_text, ""]
    for what, who, name in inside:
        out += ["=" * 72, f"{what.split(',')[0]}: {BSD3}", "=" * 72, "", who, "", BSD3_TEXT.replace("{who}", name), ""]
    out += ["=" * 72, APACHE, "=" * 72, "", apache, ""]
    text = "\n".join(out)
    if "--check" in sys.argv:
        if not OUT.exists() or OUT.read_text() != text:
            sys.exit(f"android-notices: {OUT.relative_to(ROOT)} is out of date: run scripts/android-notices.py")
        print(f"android-notices: {OUT.relative_to(ROOT)} is current ({len(deps)} libraries)")
        return
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text)
    print(f"android-notices: wrote {OUT.relative_to(ROOT)} ({len(deps)} libraries, {len(text)} bytes)")


if __name__ == "__main__":
    main()
