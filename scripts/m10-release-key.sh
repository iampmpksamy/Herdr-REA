#!/usr/bin/env bash
# OpTermix M10 S12: the Android release signing key (decision 5: made on the owner's host, kept
# outside the repository, one encrypted backup that the owner stores elsewhere).
#
#   scripts/m10-release-key.sh generate   make the key once: <dir>/optermix-release.jks and
#                                         <dir>/release-signing.properties (random passwords),
#                                         both readable by this account only. Refuses if a key
#                                         is already there: it is never replaced.
#   scripts/m10-release-key.sh show       the certificate's fingerprints (public; nothing secret)
#   scripts/m10-release-key.sh backup <folder>
#                                         one encrypted file <folder>/optermix-release-key-<date>.tar.gpg
#                                         of both files. gpg asks for a passphrase on the terminal,
#                                         and once more to open the file as a check: run it
#                                         yourself, in a terminal (it works over SSH). Keep that
#                                         file and its passphrase somewhere other than this computer.
#
# <dir> is $OPTERMIX_RELEASE_KEY_DIR, by default ~/optermix-release-key (0700). It must not be
# inside a git checkout. Android installs an update only when it is signed with the same key as
# the installed app: a lost key means every user uninstalls and pairs again.
#
# Building a signed APK: cd android && ./gradlew assembleRelease -Poptermix.signing=<dir>/release-signing.properties
set -euo pipefail
DIR=${OPTERMIX_RELEASE_KEY_DIR:-$HOME/optermix-release-key}
JKS=$DIR/optermix-release.jks
PROPS=$DIR/release-signing.properties
ALIAS=optermix
die() { echo "m10-release-key: $*" >&2; exit 3; }
command -v keytool >/dev/null || die "keytool is not on PATH (a JDK is needed: source .tools/env.sh)"
[[ $DIR == /* ]] || die "the key folder must be an absolute path"
if git -C "$(dirname "$DIR")" rev-parse --is-inside-work-tree >/dev/null 2>&1; then die "the key folder is inside a git checkout: choose another (OPTERMIX_RELEASE_KEY_DIR)"; fi

prop() { sed -n "s/^$1=//p" "$PROPS"; }

case ${1:-} in
  generate)
    [[ ! -e $JKS && ! -e $PROPS ]] || die "a key is already in $DIR: it is never replaced (see 'show')"
    umask 077
    mkdir -p "$DIR"; chmod 700 "$DIR"
    # One password for the store and the key (PKCS12 stores take one); 32 random characters.
    pass=$(head -c 24 /dev/urandom | base64 | tr -d '\n=+/' | cut -c1-32)
    [[ ${#pass} -ge 24 ]] || die "could not make a password"
    printf 'storeFile=%s\nstorePassword=%s\nkeyAlias=%s\nkeyPassword=%s\n' "$JKS" "$pass" "$ALIAS" "$pass" > "$PROPS"
    # The password goes to keytool through the environment, never on a command line.
    STOREPASS=$pass keytool -genkeypair -keystore "$JKS" -storetype PKCS12 -alias "$ALIAS" \
      -keyalg RSA -keysize 4096 -sigalg SHA256withRSA -validity 10950 -dname "CN=OpTermix" \
      -storepass:env STOREPASS -keypass:env STOREPASS >/dev/null
    chmod 600 "$JKS" "$PROPS"
    echo "made $JKS and $PROPS (this account only)"
    "$0" show
    echo "Now make the backup yourself, in a terminal: $0 backup <a folder>"
    ;;
  show)
    [[ -f $JKS && -f $PROPS ]] || die "no key in $DIR yet (see 'generate')"
    STOREPASS=$(prop storePassword) keytool -list -v -keystore "$JKS" -alias "$ALIAS" -storepass:env STOREPASS \
      | grep -E 'Owner:|Valid from:|SHA1:|SHA256:|Signature algorithm name:|Subject Public Key Algorithm:'
    ;;
  backup)
    out=${2:?backup needs a folder to write to}
    [[ -f $JKS && -f $PROPS ]] || die "no key in $DIR yet (see 'generate')"
    command -v gpg >/dev/null || die "gpg is not installed"
    [[ -d $out && -w $out ]] || die "$out is not a folder this account can write to"
    [[ -t 0 ]] || die "run this in a terminal: gpg asks for the passphrase there"
    file=$out/optermix-release-key-$(date +%Y%m%d).tar.gpg
    [[ ! -e $file ]] || die "$file exists already"
    # gpg asks on this terminal itself (loopback). Its agent's own prompt cannot: the input is the
    # piped archive, and over SSH there is no desktop ("Inappropriate ioctl for device").
    GPG_TTY=$(tty)
    export GPG_TTY
    echo "Choose a passphrase for the backup file and type it (nothing is shown while you type)."
    tar -C "$DIR" -cf - "$(basename "$JKS")" "$(basename "$PROPS")" \
      | gpg --pinentry-mode loopback --symmetric --cipher-algo AES256 --no-symkey-cache --output "$file" \
      || { rm -f "$file"; die "gpg did not write the backup"; }
    chmod 600 "$file" 2>/dev/null || true
    # Typed once only, so the file is opened again with it: a typing mistake shows now, not on
    # the day the key is needed.
    echo "Type the same passphrase once more: the file is opened with it to check it."
    if ! gpg --pinentry-mode loopback --no-symkey-cache --quiet --decrypt "$file" | tar -t >/dev/null; then
      rm -f "$file"
      die "the file could not be opened with that passphrase (a typing mistake?). Nothing was kept: run this again"
    fi
    echo "wrote $file ($(stat -c %s "$file") bytes); it opens with your passphrase and holds both files"
    echo "Keep this file and its passphrase somewhere other than this computer."
    ;;
  *) sed -n '2,20p' "$0"; exit 2 ;;
esac
