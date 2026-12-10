package com.optermix.app.notify

import android.os.Build
import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.content.edit
import com.optermix.app.MainActivity
import com.optermix.app.R
import com.optermix.app.core.InboxItem
import com.optermix.app.core.Notices
import com.optermix.app.device.HubStore
import org.json.JSONObject

/** Whether the person is looking at the app's list now (then the card is on screen, no notification). */
object Presence {
    @Volatile
    var started = false

    @Volatile
    var onList = false

    val watching: Boolean get() = started && onList
}

/**
 * Notifications for Needs You (M10 S9b, ADR-21 amendment). Off until the person turns it on.
 * A notification says which agent waits and for what; on a locked screen only "An agent needs
 * you". It has no buttons: tapping it opens that terminal in the app, where the person sees the
 * prompt before answering.
 */
object Notifier {
    const val EXTRA_REF = "open_ref"
    const val CHANNEL_NEEDS = "needs_you"
    const val CHANNEL_DONE = "finished"
    const val CHANNEL_LINK = "connection"
    const val SERVICE_ID = 1
    private const val ITEM_ID = 2
    private const val NOTE_ID = 3
    private val REF = Regex("[0-9a-f]{32}/t[0-9a-z]{1,16}")

    /** A terminal ref from a notification's intent, if it is one. */
    fun ref(intent: Intent?): String? = intent?.getStringExtra(EXTRA_REF)?.takeIf { REF.matches(it) }

    private fun prefs(context: Context) = context.getSharedPreferences("notify", Context.MODE_PRIVATE)

    private fun manager(context: Context) = context.getSystemService(NotificationManager::class.java)

    /** The person's choice in the app. */
    fun enabled(context: Context): Boolean = prefs(context).getBoolean("enabled", false)

    /** Android lets this app show notifications. */
    fun allowed(context: Context): Boolean =
        // Before Android 13 there is no notification permission to grant: the system's own switch decides.
        (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) &&
            manager(context).areNotificationsEnabled()

    fun active(context: Context): Boolean = enabled(context) && allowed(context) && HubStore(context).paired() != null

    fun setEnabled(context: Context, on: Boolean) {
        prefs(context).edit { putBoolean("enabled", on) }
        if (on) start(context) else stop(context)
    }

    /** Starts the service when it should run (the app came up, the device started, the app was updated). */
    fun start(context: Context) {
        if (!active(context)) return
        runCatching { context.startForegroundService(Intent(context, NeedsYouService::class.java)) }
    }

    /** Ends the service and takes this app's notifications away (turned off, or the Hub forgotten). */
    fun stop(context: Context) {
        context.stopService(Intent(context, NeedsYouService::class.java))
        manager(context).cancelAll()
        prefs(context).edit { remove("shown") }
    }

    fun channels(context: Context) {
        manager(context).createNotificationChannels(
            listOf(
                NotificationChannel(CHANNEL_NEEDS, "An agent needs you", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "An agent wants permission, has a question, needs a sign-in, or stopped with an error."
                    lockscreenVisibility = Notification.VISIBILITY_PRIVATE
                },
                NotificationChannel(CHANNEL_DONE, "An agent finished", NotificationManager.IMPORTANCE_DEFAULT).apply {
                    description = "An agent finished its turn and nobody has looked yet."
                    lockscreenVisibility = Notification.VISIBILITY_PRIVATE
                },
                NotificationChannel(CHANNEL_LINK, "Connection to your Hub", NotificationManager.IMPORTANCE_MIN).apply {
                    description = "Shown while OpTermix keeps a connection open to notify you."
                    setShowBadge(false)
                },
            ),
        )
    }

    private fun open(context: Context, ref: String?): PendingIntent {
        val intent = Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        if (ref != null) intent.putExtra(EXTRA_REF, ref).setAction("open:$ref")
        return PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    /** One notification per terminal (tag: its ref): a newer item of that terminal replaces it. */
    fun post(context: Context, item: InboxItem, hubName: String) {
        val text = Notices.text(item)
        val channel = if (text.urgent) CHANNEL_NEEDS else CHANNEL_DONE
        val public = Notification.Builder(context, channel).setSmallIcon(R.drawable.ic_notify).setContentTitle(text.publicTitle).setContentText("Unlock to see it.").build()
        val n = Notification.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle(text.title)
            .setContentText(text.text)
            .setStyle(Notification.BigTextStyle().bigText(text.text))
            .setSubText(hubName.ifEmpty { null })
            .setWhen(if (item.since > 0) item.since else System.currentTimeMillis())
            .setShowWhen(true)
            .setCategory(if (text.urgent) Notification.CATEGORY_MESSAGE else Notification.CATEGORY_STATUS)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .setContentIntent(open(context, item.ref))
            .setAutoCancel(true)
            .build()
        manager(context).notify(item.ref, ITEM_ID, n)
    }

    fun cancel(context: Context, ref: String) = manager(context).cancel(ref, ITEM_ID)

    /** The list is on screen: what the item notifications said is there as cards. */
    fun onScreen(context: Context) {
        val m = manager(context)
        for (n in m.activeNotifications) if (n.id == ITEM_ID) m.cancel(n.tag, n.id)
    }

    /** The service's own notification: that a connection is open, and how it is. */
    fun service(context: Context, hubName: String, state: String): Notification =
        Notification.Builder(context, CHANNEL_LINK)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle("Watching ${hubName.ifEmpty { "your Hub" }} for agents that need you")
            .setContentText(state)
            .setOngoing(true)
            .setContentIntent(open(context, null))
            // Shown at once (Android 12 and later would otherwise wait ten seconds; before that it always is).
            .apply { if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE) }
            .build()

    fun status(context: Context, hubName: String, state: String) = manager(context).notify(SERVICE_ID, service(context, hubName, state))

    /** Says once why notifications stopped for good (this device was removed from the Hub). */
    fun stopped(context: Context, reason: String) {
        val n = Notification.Builder(context, CHANNEL_DONE).setSmallIcon(R.drawable.ic_notify).setContentTitle("OpTermix notifications stopped").setContentText(reason)
            .setStyle(Notification.BigTextStyle().bigText(reason)).setContentIntent(open(context, null)).setAutoCancel(true).build()
        manager(context).notify(NOTE_ID, n)
    }

    fun loadShown(context: Context): Map<String, String> = runCatching {
        val j = JSONObject(prefs(context).getString("shown", "{}") ?: "{}")
        j.keys().asSequence().associateWith { j.getString(it) }
    }.getOrDefault(emptyMap())

    fun saveShown(context: Context, shown: Map<String, String>) {
        prefs(context).edit { putString("shown", JSONObject(shown).toString()) }
    }
}
