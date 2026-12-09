package com.optermix.app.core

/**
 * Where every OpTermix app is downloaded from (0.11.0): the files of one release on GitHub. The
 * names are the packagers' own; protocol/rea-protocol/fixtures/downloads/files.json pins them for
 * the web app (web core/apps.ts), this app and the desktop app alike.
 */
object Downloads {
    const val RELEASES = "https://github.com/iampmpksamy/OpTermix/releases"

    /** The release page that always shows the newest release. */
    const val LATEST = "$RELEASES/latest"
    private val VERSION = Regex("\\d{1,4}\\.\\d{1,4}\\.\\d{1,4}")

    enum class File(val id: String, val named: (String) -> String) {
        WINDOWS_MSI("windows_msi", { "OpTermix-$it-x64.msi" }),
        WINDOWS_ZIP("windows_zip", { "OpTermix-$it-x64.zip" }),
        LINUX_DEB("linux_deb", { "optermix_${it}_amd64.deb" }),
        LINUX_TAR("linux_tar", { "OpTermix-$it-linux-x86_64.tar.gz" }),
        ANDROID_APK("android_apk", { "OpTermix-$it.apk" }),
    }

    /**
     * The address of one file of release `version`, or the newest release's page when `version`
     * is not a plain x.y.z (nothing else is ever put into an address).
     */
    fun url(file: File, version: String): String = if (VERSION.matches(version)) "$RELEASES/download/v$version/${file.named(version)}" else LATEST
}
