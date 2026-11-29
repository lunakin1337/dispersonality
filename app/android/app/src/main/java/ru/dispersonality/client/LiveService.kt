package ru.dispersonality.client

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.IBinder
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.dispersonality_ffi.liveConfigure
import uniffi.dispersonality_ffi.liveNext
import uniffi.dispersonality_ffi.liveOpen
import uniffi.dispersonality_ffi.liveOpened
import uniffi.dispersonality_ffi.liveReport

/**
 * Фоновое слушание Telegram: пока экран закрыт, сервис держит подключение
 * и копит события в памяти ядра, чтобы профиль не отставал.
 *
 * Текст сообщений здесь не читается вовсе: `liveNext` отдаёт хеш, длину и
 * время (ADR 0016). Уведомление показывает только счётчик.
 */
class LiveService : Service() {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var listening = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        ensureChannel()
        startForeground(NotificationId, notification("слушаю Telegram", "сообщения придут и с закрытым экраном"))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ActionStop) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (!listening) {
            listening = true
            scope.launch { listen() }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    private suspend fun listen() {
        if (!prepare()) {
            stopSelf()
            return
        }
        var caught = 0
        var sinceReport = 0
        while (currentCoroutineContext().isActive) {
            val event = runCatching { liveNext(15_000u) }.getOrNull() ?: continue
            caught += 1
            sinceReport += 1
            if (caught % 3 == 0) {
                notify(caught)
            }
            if (sinceReport >= 20) {
                sinceReport = 0
                runCatching { liveReport() }
            }
        }
    }

    /** Сессия уже открыта экраном — иначе пробуем поднять из сохранённых настроек. */
    private fun prepare(): Boolean {
        if (liveOpened()) return true
        val prefs = livePrefs(this)
        val apiId = prefs.getString(ApiIdKey, "")?.toUIntOrNull() ?: return false
        val apiHash = prefs.getString(ApiHashKey, "") ?: return false
        val phone = prefs.getString(PhoneKey, "") ?: return false
        if (apiHash.isBlank() || phone.isBlank()) return false
        val sessionPath = File(filesDir, "telegram.session").absolutePath
        // Без запроса кода: сервис не должен сам инициировать вход.
        val state = runCatching { liveOpen(apiId, apiHash, phone, sessionPath) }.getOrNull() ?: return false
        if (state != "authorized") return false
        runCatching {
            liveConfigure(File(filesDir, "store.db").absolutePath, 7u, tzOffsetHours())
        }
        return true
    }

    private fun ensureChannel() {
        val manager = getSystemService(NotificationManager::class.java) ?: return
        if (manager.getNotificationChannel(ChannelId) != null) return
        val channel = NotificationChannel(ChannelId, "Слушание Telegram", NotificationManager.IMPORTANCE_LOW)
        channel.description = "Держит подключение, пока приложение закрыто"
        manager.createNotificationChannel(channel)
    }

    private fun notification(title: String, text: String): Notification {
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val stop = PendingIntent.getService(
            this,
            1,
            Intent(this, LiveService::class.java).setAction(ActionStop),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Builder(this, ChannelId)
            .setContentTitle(title)
            .setContentText(text)
            .setSmallIcon(android.R.drawable.stat_notify_chat)
            .setContentIntent(open)
            .addAction(Notification.Action.Builder(null, "остановить", stop).build())
            .setOngoing(true)
            .build()
    }

    private fun notify(caught: Int) {
        val manager = getSystemService(NotificationManager::class.java) ?: return
        manager.notify(NotificationId, notification("dispersonality слушает", "новых сообщений: $caught"))
    }

    companion object {
        private const val ChannelId = "live"
        private const val NotificationId = 42
        private const val ActionStop = "ru.dispersonality.client.STOP"

        fun start(context: Context) {
            val intent = Intent(context, LiveService::class.java)
            runCatching { context.startForegroundService(intent) }
        }

        fun stop(context: Context) {
            runCatching { context.stopService(Intent(context, LiveService::class.java)) }
        }
    }
}
