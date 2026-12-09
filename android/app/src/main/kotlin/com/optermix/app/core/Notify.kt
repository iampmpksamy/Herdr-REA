package com.optermix.app.core

/** What one Needs You item says in a notification (the lock screen shows only `publicTitle`). */
data class NoticeText(val title: String, val text: String, val publicTitle: String, val urgent: Boolean)

object Notices {
    /** The agent's own words where it gave any (`msg`), else the terminal's title, else what to do. */
    fun text(item: InboxItem): NoticeText {
        val urgent = item.kind != "done"
        val text = item.msg.ifBlank { item.title }.ifBlank { if (urgent) "Open its terminal to answer." else "Open its terminal to see the result." }
        return NoticeText(item.headline, text, if (urgent) "An agent needs you" else "An agent finished", urgent)
    }
}

/**
 * Which notifications to show: one per terminal, for the item that terminal has now. An item is
 * announced once; when it changes (a prompt answered, a turn finished) its notification is
 * replaced, and when the terminal needs nothing any more it is taken away. While the person is
 * looking at the list in the app (`watching`) nothing new is posted: the card is on screen.
 * Plain Kotlin (tested on the JVM); `shown` survives a restart of the service.
 */
class NoticeBook(shown: Map<String, String> = emptyMap()) {
    private val shown = LinkedHashMap(shown)

    data class Plan(val post: List<InboxItem>, val cancel: List<String>)

    fun plan(items: List<InboxItem>, watching: Boolean): Plan {
        val now = LinkedHashMap<String, InboxItem>()
        for (item in items.sortedBy { it.since }) now[item.ref] = item
        val cancel = ArrayList(shown.keys.filter { it !in now })
        cancel.forEach(shown::remove)
        val post = ArrayList<InboxItem>()
        for ((ref, item) in now) {
            val before = shown[ref]
            if (before == item.id) continue
            shown[ref] = item.id
            if (!watching) post += item else if (before != null) cancel += ref
        }
        while (shown.size > MAX) shown.remove(shown.keys.first())
        return Plan(post, cancel)
    }

    /** Terminal ref to the id of the item last handled for it. */
    fun shown(): Map<String, String> = LinkedHashMap(shown)

    companion object {
        const val MAX = 200
    }
}
