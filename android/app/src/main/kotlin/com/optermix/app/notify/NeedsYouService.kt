package com.optermix.app.notify

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.IBinder
import com.optermix.app.core.HubClient
import com.optermix.app.core.HubError
import com.optermix.app.core.NoticeBook
import com.optermix.app.core.SyncModel
import com.optermix.app.device.DeviceKey
import com.optermix.app.device.HubStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONObject

/**
 * Keeps one signed `rea-sync.v1` stream to the Hub open while the person wants notifications
 * (ADR-21 amendment): subscribed to `inbox` only, so it learns which agents wait and nothing
 * else. It sends nothing but its subscription: no input, no answers, no marks. Android shows that
 * it runs (a foreground service). A device the Hub has removed is told so once and the service
 * ends; any other refusal or loss is retried, slowly (2 s up to 15 minutes, at once when the
 * network returns).
 */
class NeedsYouService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var loop: Job? = null

    @Volatile
    private var socket: WebSocket? = null
    private val wake = Channel<Unit>(Channel.CONFLATED)
    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            wake.trySend(Unit)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        Notifier.channels(this)
        runCatching { getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network) }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val paired = HubStore(this).paired()
        val name = paired?.hub?.hubName.orEmpty()
        // Android wants this within seconds of startForegroundService, whatever follows.
        val shown = runCatching {
            val notification = Notifier.service(this, name, "Connecting…")
            // Android 14 and later want the service's type; Android 13 has no such type.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) startForeground(Notifier.SERVICE_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
            else startForeground(Notifier.SERVICE_ID, notification)
        }
        if (shown.isFailure || paired == null || !Notifier.active(this)) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (loop?.isActive != true) loop = scope.launch { watch(paired) }
        return START_STICKY
    }

    override fun onDestroy() {
        runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network) }
        scope.cancel()
        socket?.cancel()
        super.onDestroy()
    }

    private suspend fun watch(paired: HubStore.Paired) {
        val key = DeviceKey.load() ?: return end(null)
        val name = paired.hub.hubName
        val client = HubClient(paired.hub.url)
        val model = SyncModel(listOf("inbox"))
        val book = NoticeBook(Notifier.loadShown(this))
        var wait = FIRST_WAIT
        while (true) {
            // The Hub proves the key pinned at pairing first (and gives its clock): what an
            // impostor says is never shown as a notification.
            val same = runCatching { client.proves(key::sign, paired.hub.hubId, paired.hub.hubPubkey, paired.deviceId) }
            if (same.getOrNull() == false) return end("The address answers as another Hub than the one this device was paired with.")
            val refused = (same.exceptionOrNull() as? HubError)?.takeIf { it.status == 401 || it.status == 403 }
            if (refused?.code == "revoked") return end("This device was removed from $name. Pair it again to use the Hub.")
            // Refused for another reason (phones turned off on the Hub): asked again, slowly.
            if (refused != null) wait = wait.coerceAtLeast(REFUSED_WAIT)
            if (same.isSuccess) {
                val closed = CompletableDeferred<String>()
                socket = client.socket(key::sign, paired.hub.hubId, paired.deviceId, "/api/v2/events", "rea-sync.v1", object : WebSocketListener() {
                    override fun onOpen(webSocket: WebSocket, response: Response) {
                        webSocket.send(model.subscribe())
                    }

                    override fun onMessage(webSocket: WebSocket, text: String) {
                        val msg = runCatching { JSONObject(text) }.getOrNull() ?: return
                        val snapshot = msg.optString("type") == "snapshot"
                        val plan = synchronized(model) {
                            if (!model.apply(msg) && !snapshot) return
                            book.plan(model.inbox(), Presence.watching).also { Notifier.saveShown(this@NeedsYouService, book.shown()) }
                        }
                        plan.cancel.forEach { Notifier.cancel(this@NeedsYouService, it) }
                        plan.post.forEach { Notifier.post(this@NeedsYouService, it, name) }
                        if (snapshot) {
                            wait = FIRST_WAIT
                            Notifier.status(this@NeedsYouService, name, "Connected")
                        }
                    }

                    override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                        webSocket.close(1000, null)
                        closed.complete("")
                    }

                    override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                        closed.complete("")
                    }

                    override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                        // A refused upgrade says why: `{error:{code}}`.
                        val code = runCatching { JSONObject(response?.peekBody(4096)?.string().orEmpty()).optJSONObject("error")?.optString("code") }.getOrNull()
                        closed.complete(code.orEmpty())
                    }
                })
                val refusal = closed.await()
                socket = null
                if (refusal == "revoked") return end("This device was removed from $name. Pair it again to use the Hub.")
                // Refused for another reason (phones turned off on the Hub): asked again, slowly.
                if (refusal.isNotEmpty()) wait = wait.coerceAtLeast(REFUSED_WAIT)
            }
            Notifier.status(this, name, "Not connected. Trying again.")
            withTimeoutOrNull(wait) { wake.receive() }
            wait = (wait * 2).coerceAtMost(MAX_WAIT)
        }
    }

    /** For good: the choice is turned off (so the app shows it), and the person is told why. */
    private fun end(reason: String?) {
        if (reason != null) {
            Notifier.setEnabled(this, false)
            Notifier.stopped(this, reason)
        }
        stopSelf()
    }

    private companion object {
        const val FIRST_WAIT = 2_000L
        const val REFUSED_WAIT = 60_000L
        const val MAX_WAIT = 15 * 60_000L
    }
}

/** The device started, or the app was updated: the service runs again if the person had it on. */
class StartReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED || intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) Notifier.start(context)
    }
}
