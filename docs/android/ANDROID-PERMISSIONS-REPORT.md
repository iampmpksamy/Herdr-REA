# Android permissions report (observed)

Source: `android_package_show` (`ev_a1651469…`, permission list page `ev_7ce867e9…`).
"Why" is inferred from the libraries present; it was not observed at run time (dynamic tests blocked).

| Permission | Kind | Likely use | Herdr REA Android plan |
|---|---|---|---|
| `INTERNET` | normal | SSH connections | needed |
| `ACCESS_NETWORK_STATE` | normal | reconnect when the network changes | needed |
| `CAMERA` | dangerous (runtime) | attach a photo / scan | optional, ask only when used |
| `RECORD_AUDIO` | dangerous (runtime) | voice input to agents | optional, ask only when used |
| `READ_EXTERNAL_STORAGE`, `WRITE_EXTERNAL_STORAGE` | legacy storage | image picker on old Android | avoid; use the system photo picker |
| `USE_BIOMETRIC`, `USE_FINGERPRINT` | normal | unlock stored keys | yes, for key unlock (Android Keystore) |
| `VIBRATE` | normal | haptics / agent alerts | optional |
| `SYSTEM_ALERT_WINDOW` | special | draw over other apps (likely a React Native dev/debug default) | not needed |
| `com.android.vending.CHECK_LICENSE` | Play licensing | paid-app license check | not applicable |
| `dev.herdr.mobile.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION` | own (signature) | AndroidX-generated guard for runtime receivers | generated automatically |

Exported surface: the launcher activity (with `herdrmobile://` deep links) and the AndroidX
profile receiver. A future Herdr REA app should validate every deep-link parameter and never
accept a host, key or command from a link without the person confirming it.
