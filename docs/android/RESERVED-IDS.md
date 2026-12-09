# Reserved ids for M10+ (Android, Wear OS, stores)

Recorded in M09 (S12) so that no second rename is needed once anything is published. Since
M10 the Android app exists (`android/`, application id `com.optermix.app`); nothing of Wear OS
is built yet. The source of these
values is the "Ids M09 fixes for M10+" table and the owner decisions of 2026-11-29 in
[../MILESTONE-09-PLAN.md](../MILESTONE-09-PLAN.md). Where the two differ, the owner decision wins
(see the Linux app id below).

## The ids

| Id | Reserved value | Used by | Permanent when |
|---|---|---|---|
| Android `applicationId` (phone) | `com.optermix.app` | M10 Android app | the first Play Console upload (any track, including internal testing) |
| Wear OS `applicationId` | `com.optermix.app`, the same id as the phone app | M11 OpTermix Wear | the first Play upload of the Wear build |
| Reverse-DNS namespace | `com.optermix` | Kotlin packages and the Gradle `namespace` of every module; App Links | by convention once published (the Gradle `namespace` itself can change later; the `applicationId` cannot) |
| App Links (verified https links) | `https://optermix.app/...` (or `https://optermix.com/...`, whichever domain is bought), verified by `/.well-known/assetlinks.json` on that domain | M10, M11 | the domain is bought and the file is served |
| Custom deep-link scheme | `optermix://` | M10, M11 | the first release that registers it |
| Linux app id | `optermix` (Wayland app_id, WM class, `.desktop` id, icon name), as shipped in 0.9.0 | desktop | already in use from 0.9.0 |
| Hub device kind for phones and watches | a new kind inside the existing `/api/v2` API and `rea-*` wire names; no new wire names | M10 Hub credential for non-browser apps | the M10 Hub release |
| Play developer name | "OpTermix" | stores | reserved at M14–15; noted only |
| Microsoft Partner Center name | "OpTermix" | stores | reserved at M14–15; noted only |

## The Android release signing key (M10, 2026-12-09)

Made on the owner's host with `scripts/m10-release-key.sh generate`, kept outside the repository
(`~/optermix-release-key`, readable by the owner's account only), with one encrypted backup the
owner stores elsewhere (`scripts/m10-release-key.sh backup <folder>`). RSA 4096, valid until
2056, `CN=OpTermix`. Its certificate (public; what Android and, later, Play compare):

`SHA-256 43:C0:9E:B5:54:01:87:95:04:AF:23:DB:D1:B9:02:AA:06:3D:78:FF:6D:3D:44:1F:87:40:87:E6:59:FD:0B:14`

Every APK of `com.optermix.app` from 0.10.0 on is signed with it. It later becomes the Play
upload key (the phone and the watch app share it).

## Notes and rules

- **Phone and watch share one id.** The Wear OS Data Layer and Play's phone/watch pairing need
  the same `applicationId` and the same signing key for both apps. The M11 watch app talks to
  the Hub directly (standalone), but keeping the shared id leaves the Data Layer open. One
  upload key and one Play App Signing key therefore cover both; losing the upload key is
  recoverable through Play, losing control of the listing is not.
- **The Linux app id is `optermix`, not `com.optermix.OpTermix`.** The plan's id table proposed
  the reverse-DNS form; the owner chose `optermix` on 2026-11-29. A Flathub release would need
  its own reverse-DNS id later (for example `com.optermix.OpTermix`), with a `.desktop` rename
  at that point.
- **Deep links never add anything.** Carried from the desktop security rules
  ([FUTURE-ANDROID-ARCHITECTURE.md](FUTURE-ANDROID-ARCHITECTURE.md)): an `optermix://` or App
  Link may open a machine, workspace or Needs You item the person already has; it can never add
  a host, a Hub, a key or a command. Pairing stays an explicit in-app step.
- **Wire names stay.** Phone and watch clients use the Hub's current API (`/api/v2`), protocol
  names, cookie and storage names, and the `rea-*` labels unchanged; M09 kept them on purpose
  (owner decision 9).
- **The Hub app id stays.** The CasaOS app id, container and data folders the clients reach are
  not renamed (owner decision 4); clients only see the Hub's display name ("OpTermix Hub",
  `REA_HUB_NAME`).

## Prerequisites (the person)

These must be done before the first store upload, because the ids above become permanent then:

1. **Domains.** Buy at least `optermix.com` (for the `com.optermix` namespace) and the App Links
   domain (`optermix.app`, or use `.com`). On 2026-11-28 `.com`, `.app`, `.dev`, `.io` and `.in`
   were unregistered; this has not been checked again.
2. **Trademark searches.** The manual EUIPO, WIPO and India searches for OPTERMIX (classes 9 and
   42) are still open ([../M09-NAME-CHECK.md](../M09-NAME-CHECK.md)). A forced rename after a
   store upload would need a new `applicationId` and a new listing.
3. **Play developer account.** A new personal account needs a closed test with 12 testers for
   14 days before production (see the M11 row of [../MASTER-ROADMAP.md](../MASTER-ROADMAP.md)).

## Status

Recorded only (M09 S12, 2026-12-05). Nothing is registered, uploaded or bought by this slice.
