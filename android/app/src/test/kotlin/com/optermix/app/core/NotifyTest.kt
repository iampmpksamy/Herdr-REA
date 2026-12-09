package com.optermix.app.core

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NotifyTest {
    private fun item(n: Int, terminal: String, kind: String, msg: String = "", app: String = "claude-code", since: Long = 1000L + n) = InboxItem.of(
        JSONObject().put("id", "ib" + n.toString(16).padStart(32, '0')).put("ref", "c".repeat(32) + "/" + terminal).put("app", app).put("kind", kind)
            .put("msg", msg).put("title", "api").put("since", since).put("actions", JSONArray(listOf("open"))),
    )!!

    @Test
    fun aNotificationCarriesTheAgentsOwnWords() {
        // What the real agents report (checked against herdr-core 0.1.22 on 2026-12-09).
        val trust = Notices.text(item(1, "t1", "permission", "trust this folder"))
        assertEquals(listOf("Claude Code wants permission", "trust this folder", "An agent needs you", true), listOf(trust.title, trust.text, trust.publicTitle, trust.urgent))
        val signIn = Notices.text(item(2, "t2", "auth", "Sign in required", app = "antigravity"))
        assertEquals("Antigravity needs a sign-in" to "Sign in required", signIn.title to signIn.text)
        // No words from the agent: the terminal's title; the lock screen never shows either.
        val done = Notices.text(item(3, "t3", "done"))
        assertEquals(listOf("Claude Code finished", "api", "An agent finished", false), listOf(done.title, done.text, done.publicTitle, done.urgent))
        assertFalse(trust.publicTitle.contains("trust"))
    }

    @Test
    fun anItemIsAnnouncedOnceReplacedWhenItChangesAndTakenAwayWhenGone() {
        val book = NoticeBook()
        val asks = item(1, "t1", "permission", "Run tests?")
        assertEquals(listOf(asks) to emptyList<String>(), book.plan(listOf(asks), watching = false).let { it.post to it.cancel })
        // The same item again (a reconnect's snapshot): nothing.
        assertEquals(0, book.plan(listOf(asks), watching = false).post.size)
        // The turn finished: the terminal's notification is replaced by the new item.
        val done = item(2, "t1", "done")
        assertEquals(listOf(done), book.plan(listOf(done), watching = false).post)
        // Marked seen: taken away.
        assertEquals(listOf(asks.ref), book.plan(emptyList(), watching = false).cancel)
        assertTrue(book.shown().isEmpty())
    }

    @Test
    fun nothingIsPostedWhileThePersonLooksAtTheListAndAStaleOneIsTakenAway() {
        val book = NoticeBook()
        val asks = item(1, "t1", "permission")
        book.plan(listOf(asks), watching = false)
        // Looking at the list when it changes: no new notification, and the old one goes.
        val done = item(2, "t1", "done")
        val plan = book.plan(listOf(done), watching = true)
        assertEquals(emptyList<InboxItem>() to listOf(done.ref), plan.post to plan.cancel)
        // It is not announced later either: the person saw it.
        assertEquals(0, book.plan(listOf(done), watching = false).post.size)
        // A restart of the service keeps what was handled.
        assertEquals(0, NoticeBook(book.shown()).plan(listOf(done), watching = false).post.size)
        // Two terminals are two notifications.
        assertEquals(1, book.plan(listOf(done, item(3, "t2", "question")), watching = false).post.size)
    }
}
