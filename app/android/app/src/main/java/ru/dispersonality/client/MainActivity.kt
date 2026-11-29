package ru.dispersonality.client

import android.content.Context
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.dispersonality_ffi.ProfileReport
import uniffi.dispersonality_ffi.analyzeExport
import uniffi.dispersonality_ffi.liveBegin
import uniffi.dispersonality_ffi.liveChats
import uniffi.dispersonality_ffi.liveClose
import uniffi.dispersonality_ffi.liveConfigure
import uniffi.dispersonality_ffi.liveHistory
import uniffi.dispersonality_ffi.liveMarkRead
import uniffi.dispersonality_ffi.liveNext
import uniffi.dispersonality_ffi.liveOpen
import uniffi.dispersonality_ffi.livePause
import uniffi.dispersonality_ffi.liveReport
import uniffi.dispersonality_ffi.liveResume
import uniffi.dispersonality_ffi.liveSend
import uniffi.dispersonality_ffi.liveSubmitCode
import uniffi.dispersonality_ffi.report
import uniffi.dispersonality_ffi.setOptout

// Палитра строго из docs/skills/design-theme.md: фон, акцент, второй акцент.
internal val Bg = Color(0xFF0A1430)
internal val Accent = Color(0xFF0297DE)
internal val Second = Color(0xFFFC734D)
internal val Ink = Color(0xFFFFFFFF)

private val MetricLabels = listOf(
    "длина сообщения",
    "разброс длины",
    "сообщений в день",
    "доля ночных",
    "TTR",
    "слов в предложении",
)

// Разумный потолок для полоски каждой метрики; доля ночных и TTR уже нормированы на 1.
private val MetricScales = listOf(120.0, 4_000.0, 60.0, 1.0, 1.0, 15.0)

// api_id и api_hash вводит сам пользователь, лежат они только в приватных
// настройках приложения: в репозиторий и в APK они не попадают (AGENTS.md).
internal const val LivePrefs = "live"
internal const val ApiIdKey = "api_id"
internal const val ApiHashKey = "api_hash"
internal const val PhoneKey = "phone"

internal fun livePrefs(context: Context) =
    context.getSharedPreferences(LivePrefs, Context.MODE_PRIVATE)

/** Переходы экрана в фон и обратно: экран уступает слушание сервису. */
internal object AppLifecycle {
    var onForeground: (() -> Unit)? = null
    var onBackground: (() -> Unit)? = null
}

// Часовой пояс телефона: окна режутся по локальным суткам, как в CLI.
internal fun tzOffsetHours(epochMillis: Long = System.currentTimeMillis()): Int =
    java.util.TimeZone.getDefault().getOffset(epochMillis) / 3_600_000
// Доля полоски: у каждой метрики своя граница, иначе самая крупная схлопывает остальные в точку.
internal fun metricFraction(index: Int, value: Double, fallbackMax: Double = 0.0): Float {
    val scale = MetricScales.getOrElse(index) { fallbackMax }
    if (scale <= 0.0) return 0f
    return (kotlin.math.abs(value) / scale).coerceIn(0.0, 1.0).toFloat()
}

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
            MaterialTheme(
                colorScheme = darkColorScheme(
                    primary = Accent,
                    onPrimary = Bg,
                    secondary = Second,
                    background = Bg,
                    onBackground = Ink,
                    surface = Bg,
                    onSurface = Ink,
                )
            ) {
                Client()
            }
        }
    }
}

@Composable
private fun Client() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val dbPath = remember { File(context.filesDir, "store.db").absolutePath }
    var report by remember { mutableStateOf<ProfileReport?>(null) }
    var busy by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf("") }
    var days by remember { mutableIntStateOf(7) }

    val sessionPath = remember { File(context.filesDir, "telegram.session").absolutePath }
    val live = remember { livePrefs(context) }
    var apiId by remember { mutableStateOf(live.getString(ApiIdKey, "") ?: "") }
    var apiHash by remember { mutableStateOf(live.getString(ApiHashKey, "") ?: "") }
    var phone by remember { mutableStateOf(live.getString(PhoneKey, "") ?: "") }
    var code by remember { mutableStateOf("") }
    var liveStage by remember { mutableStateOf("off") }
    var liveCount by remember { mutableIntStateOf(0) }
    var liveBusy by remember { mutableStateOf(false) }
    var liveStatus by remember { mutableStateOf("") }
    var listenJob by remember { mutableStateOf<Job?>(null) }

    var tab by remember { mutableStateOf("chats") }
    var screen by remember { mutableStateOf("list") }
    var chats by remember { mutableStateOf(listOf<ChatEntry>()) }
    var openKey by remember { mutableStateOf("") }
    var openTitle by remember { mutableStateOf("") }
    var messages by remember { mutableStateOf(listOf<MessageEntry>()) }
    var chatBusy by remember { mutableStateOf(false) }
    var chatStatus by remember { mutableStateOf("") }
    var draft by remember { mutableStateOf("") }

    // Пока Telegram не подключён, главный экран пуст: показываем вход.
    LaunchedEffect(liveStage) {
        if (liveStage == "off") tab = "analysis"
    }

    // После входа сразу подтягиваем диалоги на главный экран.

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
            if (chats.isEmpty() && !quiet) chatStatus = "диалогов не видно — нажмите «обновить»"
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

    // Открыли чат — значит прочитали. Гасим кружок сразу, а Telegram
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

    // После входа сразу подтягиваем диалоги на главный экран.
    LaunchedEffect(liveStage) {
        if (liveStage == "listening" || liveStage == "authorized") {
            tab = "chats"
            loadChats()
        }
    }

    suspend fun pullLiveReport() {
        report = withContext(Dispatchers.IO) { liveReport() }
    }

    fun startListening() {
        listenJob?.cancel()
        listenJob = scope.launch {
            liveStage = "listening"
            liveStatus = "слушаю новые сообщения"
            var sinceReport = 0
            var lastAuto = 0L
            var lastDialog = 0L
            while (isActive) {
                val event = withContext(Dispatchers.IO) {
                    runCatching { liveNext(15_000u) }.getOrNull()
                }
                if (!isActive) break
                if (event != null) {
                    liveCount += 1
                    sinceReport += 1
                    if (sinceReport >= 20) {
                        sinceReport = 0
                        runCatching { pullLiveReport() }
                    }
                    // Новое сообщение — тихо подтягиваем список, не чаще раза в 8 с.
                    val now = System.currentTimeMillis()
                    if (tab == "chats" && screen == "list" && now - lastAuto >= 8_000L) {
                        lastAuto = now
                        runCatching { loadChats(quiet = true) }
                    }
                    // Открытый диалог тоже сам догоняет новые сообщения,
                    // не чаще раза в 4 с — иначе композер мигал бы.
                    if (tab == "chats" && screen == "dialog" && now - lastDialog >= 4_000L) {
                        lastDialog = now
                        runCatching { loadHistory(openKey, quiet = true) }
                    }
                }
            }
        }
    }

    // Холодный старт: поднимаем сохранённую сессию с диска, без запроса кода.
    // Без этого вход выглядел потерянным после каждого перезапуска (ADR 0017).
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
        liveStatus = "поднимаю сохранённую сессию…"
        val opened = withContext(Dispatchers.IO) {
            runCatching {
                val state = liveOpen(savedId, savedHash, savedPhone, sessionPath)
                if (state == "authorized") {
                    liveConfigure(dbPath, days.toUInt(), tzOffsetHours())
                }
                state
            }.getOrElse { describe(it as? Exception ?: Exception(it.message)) }
        }
        liveBusy = false
        when (opened) {
            "authorized" -> {
                liveStage = "authorized"
                liveStatus = "вход сохранён"
                startListening()
            }
            "code_needed" -> {
                liveStage = "code_needed"
                liveStatus = "сессия истекла — попросите код заново"
            }
            else -> {
                liveStage = "off"
                liveStatus = opened
            }
        }
    }


    val notifyPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { }

    // Разрешение на уведомление сервиса (Android 13+) просим один раз после входа.
    LaunchedEffect(liveStage) {
        if (liveStage == "listening" || liveStage == "authorized") {
            if (android.os.Build.VERSION.SDK_INT >= 33 &&
                context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) !=
                android.content.pm.PackageManager.PERMISSION_GRANTED
            ) {
                notifyPermission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }

    // Экран уступает слушание сервису, чтобы сообщения шли при закрытом экране.
    DisposableEffect(Unit) {
        AppLifecycle.onBackground = {
            listenJob?.cancel()
            listenJob = null
            if (liveStage == "listening" || liveStage == "authorized") {
                LiveService.start(context)
            }
        }
        AppLifecycle.onForeground = {
            LiveService.stop(context)
            if ((liveStage == "listening" || liveStage == "authorized") && listenJob == null) {
                startListening()
            }
        }
        onDispose {
            AppLifecycle.onBackground = null
            AppLifecycle.onForeground = null
        }
    }

    LaunchedEffect(Unit) {
        val loaded = withContext(Dispatchers.IO) { runCatching { report(dbPath) }.getOrNull() }
        if (loaded != null && loaded.windows > 0u) report = loaded
    }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            busy = true
            status = "читаю файл…"
            try {
                val text = withContext(Dispatchers.IO) {
                    val stream = context.contentResolver.openInputStream(uri)
                        ?: throw IllegalStateException("не удалось открыть файл")
                    stream.bufferedReader().use { it.readText() }
                }
                status = "считаю профиль…"
                val next = withContext(Dispatchers.IO) {
                    analyzeExport(exportJson = text, windowDays = days.toUInt(), dbPath = dbPath)
                }
                report = next
                status = "готово: окон ${next.windows}"
            } catch (e: Exception) {
                status = describe(e)
            } finally {
                busy = false
            }
        }
    }

    Box(Modifier.fillMaxSize().background(Bg).systemBarsPadding()) {
        Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
        if (tab == "chats") {
            if (screen == "dialog") {
                DialogScreen(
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
                        screen = "list"
                        draft = ""
                        scope.launch { loadChats() }
                    },
                )
            } else {
                ChatListScreen(
                    chats = chats,
                    busy = chatBusy,
                    status = chatStatus,
                    offline = liveStage == "off",
                    onRefresh = {
                        if (liveStage == "off") {
                            tab = "analysis"
                        } else {
                            scope.launch { loadChats() }
                        }
                    },
                    onOpen = { chat ->
                        openKey = chat.key
                        openTitle = chat.title
                        messages = emptyList()
                        chatStatus = ""
                        screen = "dialog"
                        scope.launch {
                            markRead(chat.key)
                            loadHistory(chat.key)
                        }
                    },
                    onLogin = { tab = "analysis" },
                )
            }
        } else {
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item { Header() }
            item {
                ImportCard(
                    days = days,
                    onDays = { days = it },
                    busy = busy,
                    status = status,
                    onPick = {
                        status = ""
                        picker.launch(arrayOf("application/json", "text/plain", "*/*"))
                    },
                )
            }
            item {
                LiveCard(
                    stage = liveStage,
                    busy = liveBusy,
                    status = liveStatus,
                    count = liveCount,
                    apiId = apiId,
                    onApiId = { apiId = it },
                    apiHash = apiHash,
                    onApiHash = { apiHash = it },
                    phone = phone,
                    onPhone = { phone = it },
                    code = code,
                    onCode = { code = it },
                    onRequestCode = {
                        scope.launch {
                            liveBusy = true
                            liveStatus = "подключаюсь к Telegram…"
                            try {
                                val id = apiId.trim().toUIntOrNull()
                                    ?: throw IllegalArgumentException("api_id — только цифры")
                                live.edit()
                                    .putString(ApiIdKey, apiId.trim())
                                    .putString(ApiHashKey, apiHash.trim())
                                    .putString(PhoneKey, phone.trim())
                                    .apply()
                                val state = withContext(Dispatchers.IO) {
                                    liveBegin(
                                        apiId = id,
                                        apiHash = apiHash.trim(),
                                        phone = phone.trim(),
                                        sessionPath = sessionPath,
                                    )
                                }
                                withContext(Dispatchers.IO) {
                                    liveConfigure(
                                        dbPath = dbPath,
                                        windowDays = days.toUInt(),
                                        tzOffsetHours = tzOffsetHours(),
                                    )
                                }
                                liveStage = state
                                if (state == "authorized") {
                                    liveStatus = "вход сохранён"
                                    startListening()
                                } else {
                                    liveStatus = "код отправлен в Telegram"
                                }
                            } catch (e: Exception) {
                                liveStage = "off"
                                liveStatus = describe(e)
                            } finally {
                                liveBusy = false
                            }
                        }
                    },
                    onSubmitCode = {
                        scope.launch {
                            liveBusy = true
                            try {
                                val state = withContext(Dispatchers.IO) {
                                    liveSubmitCode(code.trim())
                                }
                                if (state == "authorized") {
                                    liveStatus = "вошёл"
                                    withContext(Dispatchers.IO) {
                                        liveConfigure(
                                            dbPath = dbPath,
                                            windowDays = days.toUInt(),
                                            tzOffsetHours = tzOffsetHours(),
                                        )
                                    }
                                    startListening()
                                } else {
                                    liveStage = "code_sent"
                                    liveStatus = "нужен пароль 2FA — этот шаг ещё не поддержан"
                                }
                            } catch (e: Exception) {
                                liveStatus = describe(e)
                            } finally {
                                liveBusy = false
                            }
                        }
                    },
                    onStop = {
                        listenJob?.cancel()
                        listenJob = null
                        LiveService.stop(context)
                        scope.launch {
                            liveBusy = true
                            liveStatus = "останавливаю…"
                            try {
                                runCatching { pullLiveReport() }
                                withContext(Dispatchers.IO) { liveClose() }
                                liveStage = "off"
                                liveStatus = "остановлено: окон ${report?.windows ?: 0u}"
                            } catch (e: Exception) {
                                liveStatus = describe(e)
                            } finally {
                                liveBusy = false
                            }
                        }
                    },
                )
            }
            if (liveStage == "authorized" || liveStage == "listening" || liveStage == "code_sent") {
                item {
                    Text(
                        "чаты Telegram — на первой вкладке внизу",
                        color = Ink.copy(alpha = 0.5f),
                        fontSize = 12.sp,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
            val current = report
            if (current != null) {
                item { SummaryCard(current) }
                item { CircadianCard(current) }
                item { HorizonsCard(current) }
                item { SectionTitle("Чаты и отказ от сбора") }
                if (current.perChat.isEmpty()) {
                    item { Text("Чатов пока нет.", color = Ink.copy(alpha = 0.6f)) }
                }
                items(current.perChat, key = { it.chatHash }) { chat ->
                    ChatRow(chat = chat, busy = busy) { enabled ->
                        scope.launch {
                            busy = true
                            try {
                                report = withContext(Dispatchers.IO) {
                                    setOptout(dbPath = dbPath, chatHash = chat.chatHash, enabled = enabled)
                                }
                                status = if (enabled) "чат выключен: его окна удалены" else "чат снова включён"
                            } catch (e: Exception) {
                                status = describe(e)
                            } finally {
                                busy = false
                            }
                        }
                    }
                }
            }
            item { Footer() }
        }
        }
        }
        if (screen != "dialog") {
            BottomBar(tab = tab, onTab = { next ->
                if (next == "chats" && liveStage != "off") {
                    scope.launch { loadChats() }
                }
                tab = next
            })
        }
        }
    }
}

@Composable
private fun Header() {
    Column {
        Text(
            "Анализ",
            color = Ink,
            fontSize = 24.sp,
            fontWeight = FontWeight.Bold,
        )
        Text(
            "профиль по вашему архиву · ничего не уходит в сеть",
            color = Ink.copy(alpha = 0.6f),
            fontSize = 13.sp,
        )
    }
}

@Composable
private fun Footer() {
    Text(
        "ядро ${uniffi.dispersonality_ffi.coreVersion()} · данные только на этом телефоне",
        color = Ink.copy(alpha = 0.35f),
        fontSize = 11.sp,
    )
}

@Composable
private fun Card(content: @Composable () -> Unit) {
    Surface(
        color = Ink.copy(alpha = 0.05f),
        shape = RoundedCornerShape(14.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            content()
        }
    }
}

@Composable
private fun SectionTitle(text: String) {
    Text(
        text,
        color = Accent,
        fontSize = 13.sp,
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.SemiBold,
    )
}

@Composable
private fun LiveCard(
    stage: String,
    busy: Boolean,
    status: String,
    count: Int,
    apiId: String,
    onApiId: (String) -> Unit,
    apiHash: String,
    onApiHash: (String) -> Unit,
    phone: String,
    onPhone: (String) -> Unit,
    code: String,
    onCode: (String) -> Unit,
    onRequestCode: () -> Unit,
    onSubmitCode: () -> Unit,
    onStop: () -> Unit,
) {
    val listening = stage == "listening"
    Card {
        SectionTitle("2. Живая сессия Telegram")
        Text(
            "Сообщения идут с телефона напрямую, без посредника. В ядро уходят только длина, время и хеш чата — текста нет ни в отчёте, ни в базе.",
            color = Ink.copy(alpha = 0.7f),
            fontSize = 13.sp,
        )
        Field("api_id", apiId, onApiId, KeyboardType.Number)
        Field("api_hash", apiHash, onApiHash, KeyboardType.Text)
        Field("телефон, +7…", phone, onPhone, KeyboardType.Phone)
        Button(onClick = onRequestCode, enabled = !busy && !listening) {
            Text(if (stage == "code_sent") "Запросить код ещё раз" else "Получить код")
        }
        if (stage == "code_sent") {
            Field("код из Telegram", code, onCode, KeyboardType.Number)
            Button(onClick = onSubmitCode, enabled = !busy && code.isNotBlank()) {
                Text("Войти")
            }
        }
        if (listening) {
            Button(onClick = onStop, enabled = !busy) { Text("Остановить и посчитать") }
            Text("поймано сообщений: $count", color = Accent, fontSize = 13.sp)
        }
        if (status.isNotEmpty()) {
            Text(status, color = Ink.copy(alpha = 0.8f), fontSize = 13.sp)
        }
    }
}

@Composable
private fun Field(
    label: String,
    value: String,
    onChange: (String) -> Unit,
    keyboard: KeyboardType,
) {
    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        label = { Text(label) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = keyboard),
        modifier = Modifier.fillMaxWidth(),
    )
}

@Composable
private fun ImportCard(
    days: Int,
    onDays: (Int) -> Unit,
    busy: Boolean,
    status: String,
    onPick: () -> Unit,
) {
    Card {
        SectionTitle("1. Экспорт Telegram Desktop")
        Text(
            "Настройки → Экспорт данных → JSON. Выберите result.json — файл читается здесь же, наружу не отправляется.",
            color = Ink.copy(alpha = 0.7f),
            fontSize = 13.sp,
        )
        Text("окно агрегации", color = Ink.copy(alpha = 0.6f), fontSize = 12.sp)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf(7, 30, 90).forEach { value ->
                val selected = value == days
                Surface(
                    color = if (selected) Accent else Ink.copy(alpha = 0.10f),
                    shape = RoundedCornerShape(999.dp),
                    modifier = Modifier.clickable { onDays(value) },
                ) {
                    Text(
                        "$value дн.",
                        color = if (selected) Bg else Ink.copy(alpha = 0.8f),
                        fontSize = 13.sp,
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 7.dp),
                    )
                }
            }
        }
        Button(onClick = onPick, enabled = !busy) {
            Text(if (busy) "работаю…" else "Выбрать result.json")
        }
        if (status.isNotEmpty()) {
            Text(status, color = Ink.copy(alpha = 0.8f), fontSize = 13.sp)
        }
    }
}

@Composable
private fun SummaryCard(report: ProfileReport) {
    Card {
        SectionTitle("2. Профиль")
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Metric("${report.chats}", "чатов")
            Metric("${report.windows}", "окон")
            Metric(fmt(report.vector.getOrNull(2) ?: 0.0), "сообщ./день")
        }
        val max = report.vector.maxOfOrNull { kotlin.math.abs(it) } ?: 0.0
        report.vector.forEachIndexed { index, value ->
            Column {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(
                        MetricLabels.getOrElse(index) { "компонента ${index + 1}" },
                        color = Ink.copy(alpha = 0.6f),
                        fontSize = 12.sp,
                    )
                    Text(fmt(value), color = Ink, fontSize = 12.sp)
                }
                Box(
                    Modifier
                        .padding(top = 4.dp)
                        .fillMaxWidth()
                        .height(8.dp)
                        .background(Ink.copy(alpha = 0.08f), RoundedCornerShape(4.dp))
                ) {
                    val fraction = metricFraction(index, value, max)
                    Box(
                        Modifier
                            .fillMaxWidth(fraction.coerceIn(0.02f, 1f))
                            .height(8.dp)
                            .background(Accent, RoundedCornerShape(4.dp))
                    )
                }
            }
        }
    }
}

@Composable
private fun Metric(value: String, label: String) {
    Column {
        Text(value, color = Ink, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
        Text(label, color = Ink.copy(alpha = 0.6f), fontSize = 11.sp)
    }
}

@Composable
private fun CircadianCard(report: ProfileReport) {
    val c = report.circadian
    Card {
        SectionTitle("часы суток · ${c.messages} сообщ.")
        val peak = c.peakHour
        if (peak == null || c.messages == 0u) {
            Text("нет данных", color = Ink.copy(alpha = 0.6f), fontSize = 13.sp)
        } else {
            val max = c.hours.maxOrNull() ?: 0.0
            Row(
                modifier = Modifier.fillMaxWidth().height(104.dp),
                horizontalArrangement = Arrangement.spacedBy(2.dp),
                verticalAlignment = Alignment.Bottom,
            ) {
                c.hours.forEachIndexed { hour, share ->
                    val fraction = if (max <= 0.0) 0.02f else (share / max).toFloat()
                    Box(
                        Modifier
                            .weight(1f)
                            .fillMaxHeight(fraction.coerceIn(0.02f, 1f))
                            .background(
                                if (hour == peak.toInt()) Accent else Accent.copy(alpha = 0.45f),
                                RoundedCornerShape(topStart = 2.dp, topEnd = 2.dp),
                            ),
                    )
                }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                listOf("00", "06", "12", "23").forEach {
                    Text(it, color = Ink.copy(alpha = 0.45f), fontSize = 11.sp)
                }
            }
            Text(
                "пик ${peak}:00–${(peak + 1u) % 24u}:00 · ночь 00–06: " +
                    "%.1f%%".format(c.nightShare * 100),
                color = Ink.copy(alpha = 0.6f),
                fontSize = 13.sp,
            )
        }
    }
}

@Composable
private fun HorizonsCard(report: ProfileReport) {
    Card {
        SectionTitle("3. Горизонты 7 / 30 / 90")
        report.horizons.forEach { row ->
            Column {
                Text("${row.days} дн. · окон ${row.windows}", color = Ink, fontSize = 13.sp)
                Text(
                    row.vector.joinToString(" · ") { fmt(it) },
                    color = Ink.copy(alpha = 0.6f),
                    fontSize = 11.sp,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }
    }
}

@Composable
private fun ChatRow(
    chat: uniffi.dispersonality_ffi.ChatSummary,
    busy: Boolean,
    onToggle: (Boolean) -> Unit,
) {
    Card {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.padding(end = 8.dp)) {
                Text("чат ${chat.chatHash}", color = Ink, fontFamily = FontFamily.Monospace, fontSize = 13.sp)
                Text("окон ${chat.windows}", color = Ink.copy(alpha = 0.6f), fontSize = 11.sp)
                chat.drift?.let { drift ->
                    val delta = drift.recent - drift.baseline
                    val sign = if (delta > 0) "+" else ""
                    Text(
                        "сдвиг ${fmt(drift.baseline)} → ${fmt(drift.recent)} ($sign${fmt(delta)})",
                        color = Second,
                        fontSize = 11.sp,
                    )
                }
            }
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Switch(
                    checked = chat.optedOut,
                    onCheckedChange = onToggle,
                    enabled = !busy,
                    colors = SwitchDefaults.colors(checkedThumbColor = Second, checkedTrackColor = Second),
                )
                Text("не собирать", color = Ink.copy(alpha = 0.6f), fontSize = 10.sp)
            }
        }
    }
}

private fun fmt(value: Double): String {
    if (!value.isFinite()) return "—"
    return if (kotlin.math.abs(value) >= 100) "%.0f".format(value) else "%.2f".format(value)
}

// У исключения ffi текст лежит в reason: `message` занят Throwable.
private fun describe(error: Exception): String = when (error) {
    is uniffi.dispersonality_ffi.FfiException.Failure -> error.reason
    else -> error.message ?: error.javaClass.simpleName
}
