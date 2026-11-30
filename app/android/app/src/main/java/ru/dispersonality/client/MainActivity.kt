package ru.dispersonality.client

import android.content.Context
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.dispersonality_ffi.liveAvatars
import uniffi.dispersonality_ffi.liveBegin
import uniffi.dispersonality_ffi.liveChats
import uniffi.dispersonality_ffi.liveClose
import uniffi.dispersonality_ffi.liveDelete
import uniffi.dispersonality_ffi.liveHistory
import uniffi.dispersonality_ffi.liveMarkRead
import uniffi.dispersonality_ffi.liveNext
import uniffi.dispersonality_ffi.liveOpen
import uniffi.dispersonality_ffi.livePause
import uniffi.dispersonality_ffi.livePhoto
import uniffi.dispersonality_ffi.liveResume
import uniffi.dispersonality_ffi.liveSend
import uniffi.dispersonality_ffi.liveSubmitCode

internal const val LivePrefs = "live"
internal const val ApiIdKey = "api_id"
internal const val ApiHashKey = "api_hash"
internal const val PhoneKey = "phone"

internal fun livePrefs(context: Context) =
    context.getSharedPreferences(LivePrefs, Context.MODE_PRIVATE)

/// Переходы экрана в фон и обратно: экран уступает слушание сервису.
internal object AppLifecycle {
    var onForeground: (() -> Unit)? = null
    var onBackground: (() -> Unit)? = null
}

/** Причина ошибки без стектрейса — её видно в интерфейсе. */
internal fun describe(error: Throwable): String =
    error.message?.takeIf { it.isNotBlank() } ?: error::class.simpleName ?: "ошибка"

class MainActivity : ComponentActivity() {

    override fun onStart() {
        super.onStart()
        AppLifecycle.onForeground?.invoke()
    }

    override fun onStop() {
        AppLifecycle.onBackground?.invoke()
        super.onStop()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            DispersionTheme {
                Client()
            }
        }
    }
}

@Composable
private fun Client() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    val sessionPath = remember { File(context.filesDir, "telegram.session").absolutePath }
    val prefs = remember { livePrefs(context) }

    var apiId by remember { mutableStateOf(prefs.getString(ApiIdKey, "") ?: "") }
    var apiHash by remember { mutableStateOf(prefs.getString(ApiHashKey, "") ?: "") }
    var phone by remember { mutableStateOf(prefs.getString(PhoneKey, "") ?: "") }
    var code by remember { mutableStateOf("") }
    var liveStage by remember { mutableStateOf("off") }
    var liveBusy by remember { mutableStateOf(false) }
    var liveStatus by remember { mutableStateOf("") }
    var listenJob by remember { mutableStateOf<Job?>(null) }

    var tab by remember { mutableStateOf("chats") }
    var screen by remember { mutableStateOf("chats") }
    var chats by remember { mutableStateOf(listOf<ChatEntry>()) }
    var chatsLoaded by remember { mutableStateOf(false) }
    var openKey by remember { mutableStateOf("") }
    var openTitle by remember { mutableStateOf("") }
    var messages by remember { mutableStateOf(listOf<MessageEntry>()) }
    var chatBusy by remember { mutableStateOf(false) }
    var chatStatus by remember { mutableStateOf("") }
    var draft by remember { mutableStateOf("") }
    var chatTick by remember { mutableIntStateOf(0) }
    var profileKey by remember { mutableStateOf("") }

    // Плеер живёт на уровне экрана: музыка не обрывается при переходе в чаты.
    val music = remember { MusicController(context) }
    DisposableEffect(Unit) { onDispose { music.release() } }

    val authorized = liveStage == "listening" || liveStage == "authorized"

    suspend fun loadChats(quiet: Boolean = false) {
        if (!quiet) {
            chatBusy = true
            chatStatus = ""
        }
        try {
            chats = withContext(Dispatchers.IO) {
                livePause()
                try {
                    liveChats(60u, File(context.cacheDir, "avatars").absolutePath)
                        .map { it.toEntry() }
                } finally {
                    liveResume()
                }
            }
            chatsLoaded = true
            if (chats.isEmpty() && !quiet) chatStatus = "диалогов не видно — обновите список"
            // Фото профилей догружаем следом: список уже на экране, аватары
            // подставляются по мере скачивания, первый экран не ждёт сеть.
            val missing = chats.filter { it.avatar.isEmpty() }.map { it.key }
            if (missing.isNotEmpty()) {
                val dir = File(context.cacheDir, "avatars").absolutePath
                val found = withContext(Dispatchers.IO) {
                    livePause()
                    try {
                        runCatching { liveAvatars(missing, dir) }.getOrDefault(emptyList())
                    } finally {
                        liveResume()
                    }
                }
                if (found.isNotEmpty()) {
                    val byKey = found.associate { it.key to it.path }
                    chats = chats.map { row -> byKey[row.key]?.let { row.copy(avatar = it) } ?: row }
                }
            }
        } catch (e: Exception) {
            if (!quiet) chatStatus = describe(e)
        } finally {
            if (!quiet) chatBusy = false
        }
    }

    suspend fun loadHistory(key: String, quiet: Boolean = false) {
        if (!quiet) {
            chatBusy = true
            chatStatus = ""
        }
        try {
            messages = withContext(Dispatchers.IO) {
                livePause()
                try {
                    liveHistory(key, 60u).map { it.toEntry() }
                } finally {
                    liveResume()
                }
            }
        } catch (e: Exception) {
            if (!quiet) chatStatus = describe(e)
        } finally {
            if (!quiet) chatBusy = false
        }
    }

    // Открыли чат — значит прочитали. Кружок гаснет сразу, Telegram
    // оповещаем в фоне: остальные клиенты увидят то же самое.
    suspend fun markRead(key: String) {
        chats = clearUnread(chats, key)
        withContext(Dispatchers.IO) {
            runCatching {
                livePause()
                try {
                    liveMarkRead(key)
                } finally {
                    liveResume()
                }
            }
        }
    }

    suspend fun sendDraft(key: String) {
        val text = draft.trim()
        if (text.isEmpty()) return
        chatBusy = true
        chatStatus = ""
        try {
            val sent = withContext(Dispatchers.IO) {
                livePause()
                try {
                    liveSend(key, text).toEntry()
                } finally {
                    liveResume()
                }
            }
            messages = messages + sent
            draft = ""
        } catch (e: Exception) {
            chatStatus = describe(e)
        } finally {
            chatBusy = false
        }
    }

    suspend fun photoFor(messageId: Int): String? {
        val key = openKey
        if (key.isEmpty()) return null
        return withContext(Dispatchers.IO) {
            runCatching {
                livePause()
                try {
                    livePhoto(key, messageId, File(context.cacheDir, "photos").absolutePath)
                } finally {
                    liveResume()
                }
            }.getOrNull()?.takeIf { it.isNotEmpty() }
        }
    }

    suspend fun deleteMessage(message: MessageEntry) {
        withContext(Dispatchers.IO) {
            runCatching {
                livePause()
                try {
                    liveDelete(openKey, message.id)
                } finally {
                    liveResume()
                }
            }
        }
        messages = messages.filterNot { it.id == message.id }
    }

    fun logoutTelegram() {
        listenJob?.cancel()
        listenJob = null
        scope.launch {
            withContext(Dispatchers.IO) { runCatching { liveClose() } }
            prefs.edit().clear().apply()
            runCatching { File(sessionPath).delete() }
            LiveService.stop(context)
            chats = emptyList()
            chatsLoaded = false
            messages = emptyList()
            openKey = ""
            openTitle = ""
            profileKey = ""
            liveStage = "off"
            liveStatus = ""
            screen = "chats"
            tab = "chats"
        }
    }

    fun startListening() {
        listenJob?.cancel()
        listenJob = scope.launch {
            liveStage = "listening"
            liveStatus = ""
            var lastAuto = 0L
            var lastDialog = 0L
            while (isActive) {
                val event = withContext(Dispatchers.IO) {
                    runCatching { liveNext(15_000u) }.getOrNull()
                }
                if (!isActive) break
                if (event == null) continue
                chatTick += 1
                // Новое сообщение — тихо подтягиваем список, не чаще раза в 8 с.
                val now = System.currentTimeMillis()
                if (tab == "chats" && screen == "chats" && now - lastAuto >= 8_000L) {
                    lastAuto = now
                    runCatching { loadChats(quiet = true) }
                }
                // Открытый диалог догоняет новые сообщения не чаще раза в 4 с,
                // иначе композер мигал бы.
                if (tab == "chats" && screen == "dialog" && now - lastDialog >= 4_000L) {
                    lastDialog = now
                    runCatching { loadHistory(openKey, quiet = true) }
                }
            }
        }
    }

    // Холодный старт: поднимаем сохранённую сессию с диска, без запроса кода
    // (ADR 0017). Иначе вход выглядел потерянным после каждого перезапуска.
    LaunchedEffect(Unit) {
        val saved = livePrefs(context)
        val savedId = saved.getString(ApiIdKey, "")?.toUIntOrNull() ?: return@LaunchedEffect
        val savedHash = saved.getString(ApiHashKey, "")?.trim().orEmpty()
        val savedPhone = saved.getString(PhoneKey, "")?.trim().orEmpty()
        if (savedHash.isEmpty() || savedPhone.isEmpty()) return@LaunchedEffect
        apiId = savedId.toString()
        apiHash = savedHash
        phone = savedPhone
        liveBusy = true
        val opened = withContext(Dispatchers.IO) {
            runCatching { liveOpen(savedId, savedHash, savedPhone, sessionPath) }
                .getOrElse { describe(it as? Exception ?: Exception(it.message)) }
        }
        liveBusy = false
        when (opened) {
            "authorized" -> {
                liveStage = "authorized"
                startListening()
            }
            "code_needed" -> {
                liveStage = "code_needed"
                liveStatus = "сессия истекла — запросите код заново"
            }
            else -> {
                liveStage = "off"
                liveStatus = opened
            }
        }
    }

    // После входа сразу подтягиваем диалоги на главный экран.
    LaunchedEffect(authorized) {
        if (authorized && !chatsLoaded) loadChats()
    }

    val notifyPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { }

    // Разрешение на уведомление сервиса (Android 13+) просим один раз после входа.
    LaunchedEffect(authorized) {
        if (authorized &&
            android.os.Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) !=
            android.content.pm.PackageManager.PERMISSION_GRANTED
        ) {
            notifyPermission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    // Экран уступает слушание сервису, чтобы сообщения шли при закрытом экране.
    DisposableEffect(authorized) {
        AppLifecycle.onBackground = {
            listenJob?.cancel()
            listenJob = null
            if (authorized) LiveService.start(context)
        }
        AppLifecycle.onForeground = {
            LiveService.stop(context)
            if (authorized && listenJob == null) startListening()
        }
        onDispose {
            AppLifecycle.onBackground = null
            AppLifecycle.onForeground = null
        }
    }

    fun saveLogin() {
        prefs.edit()
            .putString(ApiIdKey, apiId.trim())
            .putString(ApiHashKey, apiHash.trim())
            .putString(PhoneKey, phone.trim())
            .apply()
    }

    fun requestCode() {
        scope.launch {
            liveBusy = true
            liveStatus = "подключаюсь к Telegram…"
            try {
                val id = apiId.trim().toUIntOrNull()
                    ?: throw IllegalArgumentException("api_id — только цифры")
                saveLogin()
                val state = withContext(Dispatchers.IO) {
                    liveBegin(
                        apiId = id,
                        apiHash = apiHash.trim(),
                        phone = phone.trim(),
                        sessionPath = sessionPath,
                    )
                }
                liveStage = state
                if (state == "authorized") {
                    liveStatus = ""
                    screen = "chats"
                    startListening()
                } else {
                    liveStage = "code_sent"
                    liveStatus = "код отправлен в Telegram"
                }
            } catch (e: Exception) {
                liveStage = "off"
                liveStatus = describe(e)
            } finally {
                liveBusy = false
            }
        }
    }

    fun submitCode() {
        scope.launch {
            liveBusy = true
            try {
                val state = withContext(Dispatchers.IO) { liveSubmitCode(code.trim()) }
                if (state == "authorized") {
                    liveStatus = ""
                    code = ""
                    screen = "chats"
                    startListening()
                } else if (state == "password_required") {
                    liveStatus = "у аккаунта включён пароль 2FA — этот экран его пока не спрашивает"
                } else {
                    liveStatus = "Telegram не принял код"
                }
            } catch (e: Exception) {
                liveStatus = describe(e)
            } finally {
                liveBusy = false
            }
        }
    }

    fun openChat(chat: ChatEntry) {
        profileKey = ""
        openKey = chat.key
        openTitle = chat.title
        messages = emptyList()
        chatStatus = ""
        screen = "dialog"
        scope.launch {
            markRead(chat.key)
            loadHistory(chat.key)
        }
    }

    val drawer = rememberDrawerState(DrawerValue.Closed)
    val version = "0.7.0"

    ModalNavigationDrawer(
        drawerState = drawer,
        gesturesEnabled = screen == "chats" && tab == "chats",
        drawerContent = {
            AppDrawer(
                name = if (authorized) "Мой профиль" else "Не подключён",
                phone = phone,
                contacts = chats.count { it.isUser },
                tab = tab,
                version = version,
                onTab = {
                    tab = it
                    if (it == "chats") screen = "chats"
                    scope.launch { drawer.close() }
                },
                onContacts = {
                    screen = "contacts"
                    scope.launch { drawer.close() }
                },
                onSettings = {
                    screen = "settings"
                    scope.launch { drawer.close() }
                },
            )
        },
    ) {
        Box(Modifier.fillMaxSize().background(Bg).systemBarsPadding()) {
            Column(Modifier.fillMaxSize()) {
                Box(Modifier.weight(1f)) {
                    when {
                        screen == "login" -> TelegramLoginScreen(
                            apiId = apiId,
                            onApiId = { apiId = it },
                            apiHash = apiHash,
                            onApiHash = { apiHash = it },
                            phone = phone,
                            onPhone = { phone = it },
                            code = code,
                            onCode = { code = it },
                            stage = liveStage,
                            busy = liveBusy,
                            status = liveStatus,
                            onRequestCode = { requestCode() },
                            onSubmitCode = { submitCode() },
                            onBack = { screen = "chats" },
                        )

                        screen == "profile" -> ProfileScreen(
                            chat = chats.firstOrNull { it.key == profileKey },
                            phone = phone,
                            onBack = { screen = "chats" },
                            onWrite = { chat -> openChat(chat) },
                        )

                        screen == "contacts" -> ContactsScreen(
                            chats = chats,
                            onBack = { screen = "chats" },
                            onOpen = { chat -> openChat(chat) },
                            onProfile = {
                                profileKey = it.key
                                screen = "profile"
                            },
                        )

                        screen == "settings" -> SettingsScreen(
                            phone = phone,
                            apiId = apiId,
                            version = version,
                            vkConnected = vkPrefs(context)
                                .getString(VkTokenKey, "").orEmpty().isNotBlank(),
                            onBack = { screen = "chats" },
                            onLogout = { logoutTelegram() },
                            onVkLogout = {
                                vkPrefs(context).edit().remove(VkTokenKey).remove(VkNameKey).apply()
                            },
                        )

                        tab == "music" -> MusicScreen(controller = music)

                        screen == "dialog" -> DialogScreen(
                            title = openTitle,
                            chatKey = openKey,
                            avatar = chats.firstOrNull { it.key == openKey }?.avatar ?: "",
                            messages = messages,
                            draft = draft,
                            onDraft = { draft = it },
                            busy = chatBusy,
                            status = chatStatus,
                            onSend = { scope.launch { sendDraft(openKey) } },
                            onRefresh = { scope.launch { loadHistory(openKey) } },
                            onBack = {
                                screen = "chats"
                                draft = ""
                                scope.launch { loadChats() }
                            },
                            onOpenProfile = {
                                profileKey = openKey
                                screen = "profile"
                            },
                            onReply = { message ->
                                draft = "«${message.text.take(80)}» "
                            },
                            onDelete = { message -> scope.launch { deleteMessage(message) } },
                            onPhoto = { id -> photoFor(id) },
                        )

                        else -> ChatListScreen(
                            chats = chats,
                            busy = chatBusy,
                            status = chatStatus,
                            offline = !authorized,
                            onRefresh = {
                                if (!authorized) screen = "login" else scope.launch { loadChats() }
                            },
                            onOpen = { chat -> openChat(chat) },
                            onLogin = { screen = "login" },
                            onMenu = { scope.launch { drawer.open() } },
                            onProfile = {
                                profileKey = it.key
                                screen = "profile"
                            },
                            onRead = {
                                scope.launch {
                                    chats = clearUnread(chats, it.key)
                                    withContext(Dispatchers.IO) {
                                        runCatching { liveMarkRead(it.key) }
                                    }
                                }
                            },
                        )
                    }
                }

                if (screen != "login" && authorized && music.current != null) {
                    MiniPlayer(controller = music)
                }

                if (screen != "login") {
                    BottomBar(tab = tab, onTab = { tab = it; if (it == "chats") screen = "chats" })
                }
            }
        }
    }
}
