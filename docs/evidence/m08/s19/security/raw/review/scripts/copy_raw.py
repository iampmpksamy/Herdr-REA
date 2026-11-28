#!/usr/bin/env python3
"""S19 security review: copy the raw outputs the per-row results cite into the repository
(docs/evidence/m08/s19/security/raw/), redacted, then scan the copies for secrets and personal data.

  python3 -I copy_raw.py official|review|scan

official: the official run (s19sec/run), its follow-up, the dev runs the findings cite, the scripts.
review:   this review round (s19rv/run).
scan:     only the scan of raw/ (prints counts and file:line of each hit, never the matched value)."""
import glob, json, os, re, shutil, socket, sys

HOME = os.path.expanduser("~")
REPO = f"{HOME}/herdr-rea-linux/app"
SCR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # the scratchpad
SEC = f"{SCR}/s19sec"
RV = f"{SCR}/s19rv"
RAW = f"{REPO}/docs/evidence/m08/s19/security/raw"
HOST = socket.gethostname()
USER = os.path.basename(HOME)

B64U = r"[A-Za-z0-9_-]"
def randomish(s):
    """A 43/86-character base64url run that looks like key material (a lowercase letter and an
    uppercase letter or digit), not a snake_case or kebab-case identifier such as a test name."""
    if not re.search(r"[A-Z]", s) and len(re.findall(r"[_-]", s)) >= 3:
        return False  # a lowercase snake/kebab identifier (a test name such as a_2_mib_herdr_app_...)
    return bool(re.search(r"[a-z]", s)) and bool(re.search(r"[A-Z0-9]", s))
def redact(t):
    t = t.replace(SCR, "<scratchpad>").replace(REPO, "<repo>").replace(HOME, "~")
    t = t.replace("<workdir>", "<workdir>")
    t = re.sub(re.escape(HOST), "<host>", t)
    t = re.sub(rf"(?<![A-Za-z0-9]){re.escape(USER)}(?![A-Za-z0-9])", "<user>", t)
    t = re.sub(rf"(?<!{B64U}){B64U}{{86}}(?!{B64U})", lambda m: "<b64u-sig>" if randomish(m.group(0)) else m.group(0), t)
    t = re.sub(rf"(?<!{B64U}){B64U}{{43}}(?!{B64U})", lambda m: "<b64u-key>" if randomish(m.group(0)) else m.group(0), t)
    t = re.sub(r"((?:__Host-)?rea_session=<cookie>;\s\"'\\]+", r"\1<cookie>", t)
    t = re.sub(r"((?i:bearer)\s+)[A-Za-z0-9._~+/=-]{8,}", r"\1<token>", t)
    return t

def copy(src, dst):
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if src.endswith((".png", ".jpg", ".webm", ".zip")):
        return False
    with open(src, "rb") as f:
        data = f.read()
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = data.decode("utf-8", errors="replace")
    with open(dst, "w") as f:
        f.write(redact(text))
    return True

SKIP = re.compile(r"(^|/)(snap-|followup-snap-|dev\d?-snap-|home-ssh|sshtest-)|\.sha$|\.png$")

def tree(src_dir, dst_dir, pattern="*"):
    n = 0
    for p in sorted(glob.glob(f"{src_dir}/{pattern}")):
        if os.path.isfile(p) and not SKIP.search(os.path.relpath(p, src_dir)):
            n += copy(p, f"{dst_dir}/{os.path.basename(p)}")
    return n

def official():
    out = {}
    out["official/out"] = tree(f"{SEC}/run/out", f"{RAW}/official/out")
    out["official/logs"] = tree(f"{SEC}/run/logs", f"{RAW}/official/logs")
    for f in ("steps.jsonl", "tree.txt", "done.txt"):
        copy(f"{SEC}/run/{f}", f"{RAW}/official/{f}")
    for f in ("a-rust.sh", "b-suites.sh", "c-gui.sh", "b2-connector.sh", "lib.sh"):
        copy(f"{SEC}/run/{f}", f"{RAW}/official/scripts/{f}")
    copy(f"{SEC}/lib.sh", f"{RAW}/official/scripts/base-lib.sh")
    # The generator as it was for the official results (the review changed it; its new form is in review/scripts).
    copy(f"{RV}/make_results.before-review.py", f"{RAW}/official/scripts/make_results.py")
    # The dev runs the findings cite (S19-SEC-1 found in dev1; S19-SEC-3 diagnosis in dev4).
    out["dev/out"] = tree(f"{SEC}/out", f"{RAW}/dev/out", "*.json")
    out["dev/logs"] = tree(f"{SEC}/logs", f"{RAW}/dev/logs")
    for f in ("dev1.sh", "dev2.sh", "dev3.sh", "dev4.sh"):
        copy(f"{SEC}/{f}", f"{RAW}/dev/scripts/{f}")
    copy(f"{SEC}/steps.jsonl", f"{RAW}/dev/steps.jsonl")
    copy(f"{SEC}/done.txt", f"{RAW}/dev/done.txt")
    return out

def review():
    out = {}
    out["review/out"] = tree(f"{RV}/run/out", f"{RAW}/review/out", "*.json")
    out["review/logs"] = tree(f"{RV}/run/logs", f"{RAW}/review/logs")
    for f in ("steps.jsonl", "tree.txt", "done.txt", "histlines-before.txt", "histlines-after.txt"):
        if os.path.exists(f"{RV}/run/{f}"):
            copy(f"{RV}/run/{f}", f"{RAW}/review/{f}")
    for f in ("rv.sh", "lib.sh"):
        copy(f"{RV}/run/{f}", f"{RAW}/review/scripts/{f}")
    for f in ("copy_raw.py", "update_findings.py", "make_review.py"):
        copy(f"{RV}/{f}", f"{RAW}/review/scripts/{f}")
    copy(f"{SEC}/make_results.py", f"{RAW}/review/scripts/make_results.py")
    return out

class Randomish:
    """A check: a line holding an n-character base64url run that looks like key material."""
    def __init__(self, n): self.rx = re.compile(rf"(?<!{B64U}){B64U}{{{n}}}(?!{B64U})")
    def search(self, line): return any(randomish(m) for m in self.rx.findall(line))

CHECKS = {
    "pem private key": re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
    "openssh key": re.compile(r"-{5}BEGIN OPENSSH"),
    "43-char base64url (key/seed/token)": Randomish(43),
    "86-char base64url (signature)": Randomish(86),
    "session cookie value": re.compile(r"rea_session=<cookie>;\s\"'\\]{6,}"),
    "bearer token": re.compile(r"(?i:bearer)\s+(?!<token>)[A-Za-z0-9._~+/=-]{16,}"),
    "csrf token value": re.compile(r"(?i)x-csrf-token\"?\s*[:=]\s*\"?[A-Za-z0-9_-]{16,}"),
    "setup token value": re.compile(r"(?i)setup[_-]?token\"?\s*[:=]\s*\"[A-Za-z0-9_-]{16,}"),
    "seed hex": re.compile(r"(?i)seed(_hex)?\"?\s*[:=]\s*\"?[0-9a-f]{64}"),
    "personal path": re.compile(re.escape(HOME) + r"|/home/" + re.escape(USER)),
    "user name": re.compile(rf"(?<![A-Za-z0-9]){re.escape(USER)}(?![A-Za-z0-9])"),
    "host name": re.compile(re.escape(HOST)),
    "scratchpad path": re.compile(re.escape(SCR)),
}

def scan():
    hits = {k: [] for k in CHECKS}
    # The whole evidence folder: raw/ and the result files next to it.
    files = [p for p in glob.glob(f"{os.path.dirname(RAW)}/**/*", recursive=True) if os.path.isfile(p)]
    for p in files:
        for i, line in enumerate(open(p, errors="replace"), 1):
            for k, rx in CHECKS.items():
                if rx.search(line):
                    hits[k].append(f"{os.path.relpath(p, os.path.dirname(RAW))}:{i}")
    size = sum(os.path.getsize(p) for p in files)
    print(json.dumps({"files": len(files), "bytes": size, "hits": {k: len(v) for k, v in hits.items()},
                      "where": {k: v[:20] for k, v in hits.items() if v}}, indent=1))
    return sum(len(v) for v in hits.values())

if __name__ == "__main__":
    what = sys.argv[1]
    if what == "official":
        print(official())
    elif what == "review":
        print(review())
    sys.exit(1 if scan() else 0)
