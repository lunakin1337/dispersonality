package ru.dispersonality.client

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.webkit.CookieManager
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Logout
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import java.net.URLDecoder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.dispersonality_ffi.vkAccountName
import uniffi.dispersonality_ffi.vkAudio
import uniffi.dispersonality_ffi.vkSearch
import uniffi.dispersonality_ffi.vkTrackUrl

internal const val VkPrefs = "vk"
internal const val VkTokenKey = "token"

/// VK пускает обычный браузер, но не WebView: без своего User-Agent
/// страница входа отвечает ошибкой «неподдерживаемый браузер».
private const val VkUserAgent =
    "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 " +
        "(KHTML, like Gecko) Chrome/122.0.0.0 Mobile Safari/537.36"
internal const val VkNameKey = "account"

internal fun vkPrefs(context: Context) =
    context.getSharedPreferences(VkPrefs, Context.MODE_PRIVATE)

/**
 * OAuth без секрета приложения: implicit flow, токен возвращается во
 * фрагменте redirect_uri. Клиент VK — Kate Mobile: у него открыт audio.
 */
private const val VkClientId = "2685278"
private const val VkAuthUrl =
    "https://oauth.vk.com/authorize?client_id=$VkClientId&scope=audio,offline" +
        "&redirect_uri=https://oauth.vk.com/blank.html&display=mobile&response_type=token&revoke=1&v=5.131"

/// Трек для списка и плеера: своя копия, без uniffi-типов в интерфейсе.
internal data class TrackRow(
    val id: Long,
    val ownerId: Long,
    val artist: String,
    val title: String,
    val duration: Int,
    val url: String,
) {
    val playable: Boolean get() = url.isNotBlank() || id != 0L
    val heading: String get() = if (artist.isBlank()) title else "$artist — $title"
}

internal fun formatDuration(seconds: Int): String {
    val total = seconds.coerceIn(0, 24 * 3_600)
    val hours = total / 3_600
    val minutes = (total % 3_600) / 60
    val rest = total % 60
    return if (hours > 0) "%d:%02d:%02d".format(hours, minutes, rest) else "%d:%02d".format(minutes, rest)
}

internal fun uniffi.dispersonality_ffi.VkTrack.toRow() = TrackRow(
    id = id,
    ownerId = ownerId,
    artist = artist,
    title = title,
    duration = duration.toInt(),
    url = url,
)

/** Токен из адреса возврата OAuth; null — адрес не тот или токена нет. */
internal fun extractVkToken(url: String?): String? {
    if (url.isNullOrBlank() || !url.contains("access_token=")) return null
    val raw = Regex("access_token=([^&]+)").find(url)?.groupValues?.get(1) ?: return null
    return runCatching { URLDecoder.decode(raw, "UTF-8") }.getOrNull()?.takeIf { it.isNotBlank() }
}

internal fun uniffi.dispersonality_ffi.VkPage.toRows(): List<TrackRow> = tracks.map { it.toRow() }

/**
 * Плеер поверх ExoPlayer: играет прямо из сети, на диск ничего не пишет.
 * Живёт на уровне экрана, поэтому музыка не смолкает при переходе в чаты.
 */
internal class MusicController(context: Context) {

    val player: ExoPlayer = ExoPlayer.Builder(context.applicationContext).build()

    var current by mutableStateOf<TrackRow?>(null)
        private set
    var playing by mutableStateOf(false)
        private set
    var failure by mutableStateOf("")
        private set
    var positionMs by mutableLongStateOf(0L)
        private set
    var durationMs by mutableLongStateOf(0L)
        private set

    private var queue: List<TrackRow> = emptyList()

    /// Как получить свежую ссылку: старые истекают, поэтому каждый запуск
    /// трека заново спрашивает VK.
    var requestPlay: ((TrackRow) -> Unit)? = null

    init {
        player.addListener(object : Player.Listener {
            override fun onIsPlayingChanged(isPlaying: Boolean) {
                playing = isPlaying
            }

            override fun onPlaybackStateChanged(state: Int) {
                if (state == Player.STATE_READY) {
                    durationMs = player.duration.coerceAtLeast(0)
                }
                if (state == Player.STATE_ENDED) next()
            }

            override fun onPlayerError(error: PlaybackException) {
                failure = "поток не открылся — проверьте сеть и повторите"
                playing = false
            }
        })
    }

    fun setQueue(tracks: List<TrackRow>) {
        queue = tracks.filter { it.playable }
    }

    fun play(track: TrackRow, url: String) {
        current = track
        failure = ""
        positionMs = 0
        durationMs = track.duration * 1_000L
        player.setMediaItem(MediaItem.fromUri(url))
        player.prepare()
        player.play()
    }

    fun toggle() {
        if (player.isPlaying) player.pause() else player.play()
    }

    fun next() = move(1)

    fun previous() {
        if (positionMs > 3_000) seekTo(0) else move(-1)
    }

    fun seekTo(ms: Long) {
        player.seekTo(ms.coerceAtLeast(0))
        positionMs = ms.coerceAtLeast(0)
    }

    fun tick() {
        positionMs = player.currentPosition.coerceAtLeast(0)
        if (durationMs <= 0) durationMs = player.duration.coerceAtLeast(0)
    }

    fun fail(message: String) {
        failure = message
        playing = false
    }

    fun stop() {
        player.stop()
        current = null
        playing = false
        positionMs = 0
    }

    fun release() {
        player.release()
    }

    private fun move(step: Int) {
        val track = current ?: return
        if (queue.isEmpty()) return
        val index = queue.indexOfFirst { it.id == track.id && it.ownerId == track.ownerId }
        if (index < 0) return
        val nextIndex = (index + step).mod(queue.size)
        requestPlay?.invoke(queue[nextIndex])
    }
}

@Composable
internal fun MusicScreen(controller: MusicController) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val prefs = remember { vkPrefs(context) }

    var token by remember { mutableStateOf(prefs.getString(VkTokenKey, "").orEmpty()) }
    var account by remember { mutableStateOf(prefs.getString(VkNameKey, "").orEmpty()) }
    var loginOpen by remember { mutableStateOf(false) }

    var tracks by remember { mutableStateOf(listOf<TrackRow>()) }
    var total by remember { mutableIntStateOf(0) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var query by remember { mutableStateOf("") }
    var section by remember { mutableStateOf("Моя музыка") }

    suspend fun load(term: String?) {
        if (token.isBlank()) return
        loading = true
        error = ""
        try {
            val page = withContext(Dispatchers.IO) {
                if (term.isNullOrBlank()) vkAudio(token, 200u, 0u)
                else vkSearch(token, term, 100u)
            }
            tracks = page.toRows()
            total = page.total.toInt()
            section = if (term.isNullOrBlank()) "Моя музыка" else "Поиск: $term"
            controller.setQueue(tracks)
        } catch (e: Exception) {
            error = describe(e)
            tracks = emptyList()
        } finally {
            loading = false
        }
    }

    // Вход в VK: один раз спрашиваем имя, чтобы в шапке был живой аккаунт.
    LaunchedEffect(token) {
        if (token.isBlank()) return@LaunchedEffect
        if (account.isBlank()) {
            account = withContext(Dispatchers.IO) {
                runCatching { vkAccountName(token) }.getOrDefault("")
            }
            prefs.edit().putString(VkNameKey, account).apply()
        }
        load(null)
    }

    fun playTrack(track: TrackRow) {
        if (token.isBlank()) return
        scope.launch {
            val fresh = withContext(Dispatchers.IO) {
                runCatching { vkTrackUrl(token, track.ownerId, track.id) }.getOrNull()
            }
            val url = fresh?.takeIf { it.isNotBlank() } ?: track.url
            if (url.isBlank()) {
                controller.fail("VK не отдал ссылку на этот трек")
                return@launch
            }
            controller.play(track, url)
        }
    }

    controller.requestPlay = { track -> playTrack(track) }

    if (loginOpen) {
        VkLoginScreen(
            onToken = { received ->
                token = received
                account = ""
                prefs.edit().putString(VkTokenKey, received).remove(VkNameKey).apply()
                loginOpen = false
            },
            onBack = { loginOpen = false },
        )
        return
    }

    Column(Modifier.fillMaxSize().background(Bg)) {
        ScreenHeader(
            title = "Музыка",
            subtitle = if (token.isBlank()) "VK · вход не выполнен" else "VK · ${account.ifBlank { "аккаунт" }}",
            action = {
                if (token.isNotBlank()) {
                    IconAction(
                        icon = Icons.AutoMirrored.Filled.Logout,
                        description = "Выйти из VK",
                        onClick = {
                            controller.stop()
                            token = ""
                            account = ""
                            tracks = emptyList()
                            prefs.edit().remove(VkTokenKey).remove(VkNameKey).apply()
                        },
                        tint = Muted,
                    )
                }
            },
        )

        if (token.isBlank()) {
            EmptyState(
                icon = Icons.Outlined.LibraryMusic,
                title = "Музыка VK — в этом же приложении",
                body = "Войдите в VK один раз: плейлист и поиск откроются здесь, " +
                    "а треки будут играть потоком — без скачивания на телефон.",
                actionLabel = "Войти в VK",
                onAction = { loginOpen = true },
            )
            return@Column
        }

        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            singleLine = true,
            leadingIcon = {
                Icon(Icons.Filled.Search, contentDescription = null, tint = Muted, modifier = Modifier.size(18.dp))
            },
            placeholder = { Text("Исполнитель или трек", fontSize = 14.sp) },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { scope.launch { load(query) } }),
            shape = RoundedCornerShape(Radius.field),
            modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l),
        )

        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l, vertical = Gap.m),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Gap.s),
        ) {
            Text(section, style = Type.title, color = Ink, modifier = Modifier.weight(1f))
            if (total > 0) {
                Text("$total треков", style = Type.small, color = Muted)
            }
        }

        when {
            loading && tracks.isEmpty() -> LoadingRows(rows = 7)

            error.isNotEmpty() -> ErrorState(error) { scope.launch { load(query.ifBlank { null }) } }

            tracks.isEmpty() -> EmptyState(
                icon = Icons.Outlined.LibraryMusic,
                title = if (query.isBlank()) "В VK пока нет аудио" else "Ничего не нашлось",
                body = if (query.isBlank()) {
                    "Добавьте музыку в VK — она появится здесь сама."
                } else {
                    "Другой запрос или очистите строку поиска."
                },
                actionLabel = if (query.isBlank()) "Обновить" else null,
                onAction = { scope.launch { load(null) } },
            )

            else -> LazyColumn(Modifier.weight(1f)) {
                items(tracks, key = { "${'$'}{it.ownerId}_${'$'}{it.id}" }) { track ->
                    val active = controller.current?.let { it.id == track.id && it.ownerId == track.ownerId } == true
                    TrackLine(
                        track = track,
                        active = active,
                        playing = active && controller.playing,
                        onPlay = {
                            if (active) controller.toggle() else playTrack(track)
                        },
                    )
                }
            }
        }

        if (loading && tracks.isNotEmpty()) {
            LinearProgressIndicator(
                modifier = Modifier.fillMaxWidth().height(2.dp),
                color = Accent,
                trackColor = Hairline,
            )
        }

        if (controller.failure.isNotEmpty()) {
            Text(
                controller.failure,
                style = Type.small,
                color = Warn,
                modifier = Modifier.padding(horizontal = Gap.l, vertical = Gap.s),
            )
        }
    }
}

@Composable
private fun TrackLine(track: TrackRow, active: Boolean, playing: Boolean, onPlay: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l, vertical = Gap.s),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Gap.m),
    ) {
        IconButton(onClick = onPlay, enabled = track.playable) {
            Icon(
                if (playing) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                contentDescription = if (playing) "Пауза" else "Играть",
                tint = if (track.playable) Accent else Muted.copy(alpha = 0.4f),
                modifier = Modifier.size(22.dp),
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                track.title.ifBlank { "Без названия" },
                color = if (active) Accent else Ink,
                fontSize = 15.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                track.artist.ifBlank { "исполнитель не указан" },
                color = Muted,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Text(formatDuration(track.duration), color = Muted, fontSize = 12.sp)
    }
}

/** Полоса плеера над нижним меню: трек, перемотка и три кнопки. */
@Composable
internal fun MiniPlayer(controller: MusicController) {
    val track = controller.current ?: return
    LaunchedEffect(controller.playing) {
        while (controller.playing) {
            controller.tick()
            delay(500)
        }
    }
    Column(
        Modifier.fillMaxWidth().background(Panel).padding(horizontal = Gap.l, vertical = Gap.s),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Gap.s)) {
            IconButton(onClick = { controller.previous() }) {
                Icon(Icons.Filled.SkipPrevious, contentDescription = "Предыдущий", tint = Ink, modifier = Modifier.size(22.dp))
            }
            IconButton(onClick = { controller.toggle() }) {
                Icon(
                    if (controller.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                    contentDescription = if (controller.playing) "Пауза" else "Играть",
                    tint = Accent,
                    modifier = Modifier.size(28.dp),
                )
            }
            IconButton(onClick = { controller.next() }) {
                Icon(Icons.Filled.SkipNext, contentDescription = "Следующий", tint = Ink, modifier = Modifier.size(22.dp))
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
                Text(track.title.ifBlank { "Без названия" }, color = Ink, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(track.artist.ifBlank { "VK Music" }, color = Muted, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            IconAction(Icons.Filled.Close, "Закрыть плеер", { controller.stop() }, tint = Muted)
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Gap.s)) {
            Text(formatDuration((controller.positionMs / 1000).toInt()), color = Muted, fontSize = 11.sp)
            Slider(
                value = controller.positionMs.toFloat(),
                onValueChange = { controller.seekTo(it.toLong()) },
                valueRange = 0f..(controller.durationMs.coerceAtLeast(1L)).toFloat(),
                modifier = Modifier.weight(1f),
            )
            Text(formatDuration((controller.durationMs / 1000).toInt()), color = Muted, fontSize = 11.sp)
        }
    }
}

/**
 * Вход в VK через WebView: токен возвращается в адресе и сразу уходит
 * в Rust, страница дальше не нужна.
 */
@Composable
internal fun VkLoginScreen(onToken: (String) -> Unit, onBack: () -> Unit) {
    var error by remember { mutableStateOf("") }
    var attempt by remember { mutableIntStateOf(0) }
    var progress by remember { mutableIntStateOf(0) }
    var finished by remember { mutableStateOf(false) }
    var manualOpen by remember { mutableStateOf(false) }
    var manual by remember { mutableStateOf("") }
    val context = LocalContext.current

    fun handoff(url: String?) {
        if (finished) return
        extractVkToken(url)?.let { token ->
            finished = true
            onToken(token)
            return
        }
        if (url != null && url.contains("error=access_denied")) {
            finished = true
            error = "Вход отменён на странице VK"
        }
    }

    Column(Modifier.fillMaxSize().background(Bg)) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.s, vertical = Gap.s),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconAction(Icons.AutoMirrored.Filled.ArrowBack, "Назад", onBack)
            Text("Вход в VK", style = Type.title, color = Ink)
        }
        Text(
            "Страница VK откроется ниже. Пароль вводится только на сайте VK; " +
                "приложение получает токен и хранит его на телефоне.",
            style = Type.small,
            color = Muted,
            modifier = Modifier.padding(horizontal = Gap.l, vertical = Gap.s),
        )
        if (progress in 1..99) {
            LinearProgressIndicator(
                progress = { progress / 100f },
                modifier = Modifier.fillMaxWidth().height(2.dp),
                color = Accent,
                trackColor = Hairline,
            )
        }
        if (error.isNotEmpty()) {
            ErrorState(error) {
                error = ""
                finished = false
                progress = 0
                attempt += 1
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.s),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = { manualOpen = !manualOpen }) {
                Text(if (manualOpen) "Скрыть ручной вход" else "Вставить токен вручную")
            }
            TextButton(onClick = {
                runCatching {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(VkAuthUrl)))
                }
            }) { Text("Открыть в браузере") }
        }
        if (manualOpen) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l, vertical = Gap.s),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Gap.s),
            ) {
                OutlinedTextField(
                    value = manual,
                    onValueChange = { manual = it },
                    label = { Text("access_token") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                TextButton(
                    enabled = manual.trim().length > 20,
                    onClick = {
                        finished = true
                        onToken(manual.trim())
                    },
                ) { Text("Войти") }
            }
            Text(
                "Токен можно скопировать из адреса после входа в браузере: " +
                    "он идёт после access_token= и до &.",
                style = Type.small,
                color = Muted,
                modifier = Modifier.padding(horizontal = Gap.l),
            )
        }
        key(attempt) {
        AndroidView(
            factory = { ctx ->
                WebView(ctx).apply {
                    settings.javaScriptEnabled = true
                    settings.domStorageEnabled = true
                    settings.userAgentString = VkUserAgent
                    settings.mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
                    settings.loadsImagesAutomatically = true
                    val page = this
                    CookieManager.getInstance().apply {
                        setAcceptCookie(true)
                        setAcceptThirdPartyCookies(page, true)
                    }
                    webChromeClient = object : android.webkit.WebChromeClient() {
                        override fun onProgressChanged(view: WebView?, newProgress: Int) {
                            progress = newProgress
                        }
                    }
                    webViewClient = object : WebViewClient() {
                        override fun shouldOverrideUrlLoading(
                            view: WebView,
                            request: WebResourceRequest,
                        ): Boolean {
                            handoff(request.url.toString())
                            return finished
                        }

                        override fun onPageFinished(view: WebView, url: String) {
                            handoff(view.url ?: url)
                        }

                        override fun onReceivedError(
                            view: WebView,
                            request: WebResourceRequest,
                            problem: WebResourceError,
                        ) {
                            if (request.isForMainFrame) {
                                error = "VK не открылся: ${problem.description}"
                            }
                        }

                        override fun onReceivedHttpError(
                            view: WebView,
                            request: WebResourceRequest,
                            response: WebResourceResponse,
                        ) {
                            if (request.isForMainFrame) {
                                error = "VK ответил ${response.statusCode} — нажмите «Повторить» " +
                                    "или войдите через браузер."
                            }
                        }
                    }
                    loadUrl(VkAuthUrl)
                }
            },
            modifier = Modifier.weight(1f).fillMaxWidth(),
        )
        }
    }
}
