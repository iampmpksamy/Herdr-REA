package com.optermix.app.core

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

/** Where the apps are downloaded from: the same files the web app and the desktop app name (the contract's fixture). */
class DownloadsTest {
    private val fx = JSONObject(File("../../protocol/rea-protocol/fixtures/downloads/files.json").readText())

    @Test
    fun everyFileIsTheOneTheFixtureNames() {
        assertEquals(fx.getString("releases"), Downloads.RELEASES)
        assertEquals(fx.getString("latest"), Downloads.LATEST)
        val files = fx.getJSONObject("files")
        assertEquals(files.keys().asSequence().toSet(), Downloads.File.entries.map { it.id }.toSet())
        for (f in Downloads.File.entries) assertEquals(files.getString(f.id), Downloads.url(f, fx.getString("version")))
    }

    @Test
    fun aVersionThatIsNotPlainGivesTheNewestReleasesPage() {
        val odd = fx.getJSONArray("not_a_version")
        for (i in 0 until odd.length()) assertEquals(odd.getString(i), Downloads.LATEST, Downloads.url(Downloads.File.ANDROID_APK, odd.getString(i)))
    }
}
