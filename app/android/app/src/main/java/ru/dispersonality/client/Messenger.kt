package ru.dispersonality.client

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.DoneAll
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.LibraryMusic
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

/// Строка списка чатов для отрисовки (ADR 0016): живёт только в памяти.
internal data class ChatEntry(
    val key: String,
    val title: String,
    val lastText: String,
    val lastWhen: Long,
    val unread: Int = 0,
    val avatar: String = "",
    val kind: String = "",
    val username: String = "",
) {
    val isUser: Boolean get() = kind == "user"
}

/** Открыли чат — его счётчик непрочитанных гаснет, остальные не трогаем. */
internal fun clearUnread(chats: List<ChatEntry>, key: String): List<ChatEntry> =
    chats.map { if (it.key == key && it.unread != 0) it.copy(unread = 0) else it }

/// Сообщение диалога для отрисовки (ADR 0016).
internal data class MessageEntry(
    val id: Int,
    val outgoing: Boolean,
    val whenUnix: Long,
    val text: String,
    val hasPhoto: Boolean = false,
)

internal fun uniffi.dispersonality_ffi.LiveChat.toEntry() =
    ChatEntry(
        key = key,
        title = title,
        lastText = lastText,
        lastWhen = lastWhen,
        unread = unread,
        avatar = avatar,
        kind = kind,
        username = username,
    )

internal fun uniffi.dispersonality_ffi.LiveMessage.toEntry() =
    MessageEntry(
        id = id,
        outgoing = outgoing,
        whenUnix = whenUnix,
        text = text,
        hasPhoto = hasPhoto,
    )

private val ClockFormat = DateTimeFormatter.ofPattern("HH:mm")
private val DayFormat = DateTimeFormatter.ofPattern("dd.MM")

/** Время сообщения: сегодня — часы, иначе дата. */
internal fun clockOf(epochSeconds: Long, nowMillis: Long = System.currentTimeMillis()): String {
    if (epochSeconds <= 0) return ""
    val zone = ZoneId.systemDefault()
    val moment = Instant.ofEpochSecond(epochSeconds).atZone(zone)
    val today = Instant.ofEpochMilli(nowMillis).atZone(zone).toLocalDate()
    return if (moment.toLocalDate() == today) moment.format(ClockFormat) else moment.format(DayFormat)
}

private val AvatarColors = listOf(
    Color(0xFF2E6BE6),
    Color(0xFF3AA76D),
    Color(0xFFB98A1F),
    Color(0xFFC25A2B),
    Color(0xFF7C4FD0),
    Color(0xFF1F8C8C),
)

internal fun avatarColor(key: String): Color =
    AvatarColors[(key.hashCode() and 0x7fffffff) % AvatarColors.size]

internal fun avatarLetter(title: String): String =
    title.trim().take(1).uppercase().ifEmpty { "?" }

/** Фотография профиля из кэша. null — файла нет или он битый, рисуем букву. */
internal fun avatarPhoto(path: String): Bitmap? {
    if (path.isBlank()) return null
    if (!File(path).isFile) return null
    return runCatching { BitmapFactory.decodeFile(path) }.getOrNull()
}

@Composable
internal fun Avatar(title: String, key: String, sizeDp: Int = 48, photo: String = "") {
    val bitmap = remember(photo) { avatarPhoto(photo) }
    Box(
        modifier = Modifier.size(sizeDp.dp).clip(CircleShape).background(avatarColor(key)),
        contentAlignment = Alignment.Center,
    ) {
        if (bitmap != null) {
            Image(
                bitmap = bitmap.asImageBitmap(),
                contentDescription = title,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            Text(
                avatarLetter(title),
                color = Ink,
                fontSize = (sizeDp / 2.3).sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
    }
}

@Composable
internal fun ChatListScreen(
    chats: List<ChatEntry>,
    busy: Boolean,
    status: String,
    offline: Boolean,
    onRefresh: () -> Unit,
    onOpen: (ChatEntry) -> Unit,
    onLogin: () -> Unit,
    onMenu: () -> Unit,
    onProfile: (ChatEntry) -> Unit,
    onRead: (ChatEntry) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    val shown = if (query.isBlank()) {
        chats
    } else {
        chats.filter {
            it.title.contains(query, ignoreCase = true) || it.lastText.contains(query, ignoreCase = true)
        }
    }
    Column(Modifier.fillMaxSize().background(Bg)) {
        ScreenHeader(
            title = "Чаты",
            subtitle = if (offline) "Telegram не подключён" else "Telegram · ${chats.size} диалогов",
            leading = {
                IconAction(
                    icon = Icons.Filled.Menu,
                    description = "Меню",
                    onClick = onMenu,
                )
            },
            action = {
                IconAction(
                    icon = Icons.Filled.Refresh,
                    description = "Обновить список",
                    onClick = onRefresh,
                    enabled = !busy && !offline,
                )
            },
        )

        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            singleLine = true,
            leadingIcon = {
                Icon(Icons.Filled.Search, contentDescription = null, tint = Muted, modifier = Modifier.size(18.dp))
            },
            placeholder = { Text("Поиск по чатам", fontSize = 14.sp) },
            shape = RoundedCornerShape(Radius.field),
            modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l),
        )

        when {
            offline -> EmptyState(
                icon = Icons.Outlined.ChatBubbleOutline,
                title = "Здесь будут ваши чаты",
                body = "Подключите Telegram по номеру телефона — переписка откроется здесь же, на телефоне.",
                actionLabel = "Подключить Telegram",
                onAction = onLogin,
            )

            busy && chats.isEmpty() -> LoadingRows()

            shown.isEmpty() && query.isNotBlank() -> EmptyState(
                icon = Icons.Filled.Search,
                title = "Ничего не нашлось",
                body = "Другой запрос или очистите строку поиска.",
            )

            shown.isEmpty() -> EmptyState(
                icon = Icons.Outlined.ChatBubbleOutline,
                title = "Диалогов пока нет",
                body = "Если вы только что вошли, подождите пару секунд и обновите список.",
                actionLabel = "Обновить",
                onAction = onRefresh,
            )

            else -> LazyColumn(Modifier.weight(1f)) {
                items(shown, key = { it.key }) { chat ->
                    ChatLine(
                        chat = chat,
                        onClick = { onOpen(chat) },
                        onProfile = { onProfile(chat) },
                        onRead = { onRead(chat) },
                    )
                }
            }
        }

        if (status.isNotEmpty()) {
            Text(
                status,
                color = Warn,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = Gap.l, vertical = Gap.s),
            )
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ChatLine(
    chat: ChatEntry,
    onClick: () -> Unit,
    onProfile: () -> Unit,
    onRead: () -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Box {
        Row(
            modifier = Modifier.fillMaxWidth()
                .combinedClickable(onClick = onClick, onLongClick = { menu = true })
                .padding(horizontal = Gap.l, vertical = Gap.m),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Gap.m),
        ) {
            Avatar(title = chat.title, key = chat.key, photo = chat.avatar)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        chat.title,
                        color = Ink,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(clockOf(chat.lastWhen), color = Muted, fontSize = 11.sp)
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Gap.s)) {
                    Text(
                        chat.lastText.ifEmpty { "—" },
                        color = Muted,
                        fontSize = 13.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (chat.unread > 0) {
                        Box(
                            modifier = Modifier
                                .background(Accent, CircleShape)
                                .padding(horizontal = 7.dp, vertical = 2.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                if (chat.unread > 99) "99+" else chat.unread.toString(),
                                color = Bg,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                    }
                }
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            DropdownMenuItem(
                text = { Text("Профиль") },
                onClick = { menu = false; onProfile() },
            )
            DropdownMenuItem(
                text = { Text("Отметить прочитанным") },
                onClick = { menu = false; onRead() },
            )
        }
    }
}

@Composable
internal fun DialogScreen(
    title: String,
    chatKey: String,
    messages: List<MessageEntry>,
    draft: String,
    onDraft: (String) -> Unit,
    busy: Boolean,
    status: String,
    onSend: () -> Unit,
    onRefresh: () -> Unit,
    onBack: () -> Unit,
    onOpenProfile: () -> Unit,
    onReply: (MessageEntry) -> Unit,
    onDelete: (MessageEntry) -> Unit,
    onPhoto: suspend (Int) -> String?,
    avatar: String = "",
) {
    val listState = rememberLazyListState()
    LaunchedEffect(messages.size) {
        if (messages.isNotEmpty()) {
            listState.animateScrollToItem(messages.lastIndex)
        }
    }
    Column(Modifier.fillMaxSize().background(Bg)) {
        Row(
            modifier = Modifier.fillMaxWidth()
                .background(Ink.copy(alpha = 0.04f))
                .padding(horizontal = Gap.s, vertical = Gap.s),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Gap.s),
        ) {
            IconAction(
                icon = Icons.AutoMirrored.Filled.ArrowBack,
                description = "Назад к чатам",
                onClick = onBack,
            )
            Avatar(title = title, key = chatKey, sizeDp = 36, photo = avatar)
            Column(
                Modifier.weight(1f).clickable(onClick = onOpenProfile),
                verticalArrangement = Arrangement.spacedBy(1.dp),
            ) {
                Text(
                    title,
                    color = Ink,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    if (busy) "обновляю…" else "Telegram · профиль",
                    color = Muted,
                    fontSize = 11.sp,
                )
            }
            IconAction(
                icon = Icons.Filled.Refresh,
                description = "Обновить историю",
                onClick = onRefresh,
                enabled = !busy,
            )
        }

        if (busy && messages.isEmpty()) {
            LoadingRows(rows = 5)
        } else if (messages.isEmpty()) {
            EmptyState(
                icon = Icons.Outlined.ChatBubbleOutline,
                title = "Сообщений пока нет",
                body = "Напишите первым — сообщение уйдёт в Telegram.",
            )
        }

        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f).padding(horizontal = 10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
            contentPadding = PaddingValues(vertical = Gap.m),
        ) {
            items(messages, key = { it.id }) { message ->
                Bubble(
                    message = message,
                    onReply = onReply,
                    onDelete = onDelete,
                    onPhoto = onPhoto,
                )
            }
        }

        if (status.isNotEmpty()) {
            Text(
                status,
                color = Warn,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 4.dp),
            )
        }

        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = Gap.s),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(Gap.s),
        ) {
            OutlinedTextField(
                value = draft,
                onValueChange = onDraft,
                modifier = Modifier.weight(1f),
                placeholder = { Text("Сообщение", fontSize = 14.sp) },
                maxLines = 5,
                shape = RoundedCornerShape(22.dp),
            )
            Button(
                onClick = onSend,
                enabled = !busy && draft.isNotBlank(),
                shape = CircleShape,
                colors = ButtonDefaults.buttonColors(
                    containerColor = Accent,
                    contentColor = Bg,
                    disabledContainerColor = Accent.copy(alpha = 0.3f),
                    disabledContentColor = Bg.copy(alpha = 0.5f),
                ),
                modifier = Modifier.size(48.dp),
                contentPadding = PaddingValues(0.dp),
            ) {
                Icon(Icons.AutoMirrored.Filled.Send, contentDescription = "Отправить", modifier = Modifier.size(20.dp))
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Bubble(
    message: MessageEntry,
    onReply: (MessageEntry) -> Unit,
    onDelete: (MessageEntry) -> Unit,
    onPhoto: suspend (Int) -> String?,
) {
    val clipboard = LocalClipboardManager.current
    var menu by remember { mutableStateOf(false) }
    var confirm by remember { mutableStateOf(false) }
    var photoPath by remember(message.id) { mutableStateOf<String?>(null) }
    var photoFailed by remember(message.id) { mutableStateOf(false) }

    LaunchedEffect(message.id, message.hasPhoto) {
        if (message.hasPhoto) {
            photoPath = runCatching { onPhoto(message.id) }.getOrNull()
            photoFailed = photoPath.isNullOrEmpty()
        }
    }

    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = if (message.outgoing) Arrangement.End else Arrangement.Start,
    ) {
        Box {
            Surface(
                color = if (message.outgoing) Accent.copy(alpha = 0.28f) else Ink.copy(alpha = 0.07f),
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.widthIn(max = 310.dp)
                    .combinedClickable(onClick = {}, onLongClick = { menu = true }),
            ) {
                Column(
                    Modifier.padding(start = 6.dp, end = 10.dp, top = 6.dp, bottom = 6.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (message.hasPhoto) {
                        PhotoContent(path = photoPath, failed = photoFailed)
                    }
                    Row(
                        Modifier.padding(horizontal = 6.dp),
                        verticalAlignment = Alignment.Bottom,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (message.text.isNotEmpty()) {
                            Text(
                                message.text,
                                color = Ink,
                                fontSize = 15.sp,
                                lineHeight = 20.sp,
                                modifier = Modifier.weight(1f, fill = false),
                            )
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(clockOf(message.whenUnix), color = Muted, fontSize = 10.sp)
                            if (message.outgoing) {
                                Icon(
                                    Icons.Filled.DoneAll,
                                    contentDescription = "Отправлено",
                                    tint = Muted,
                                    modifier = Modifier.size(13.dp).padding(start = 3.dp),
                                )
                            }
                        }
                    }
                }
            }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                DropdownMenuItem(
                    text = { Text("Копировать") },
                    onClick = {
                        menu = false
                        clipboard.setText(AnnotatedString(message.text))
                    },
                )
                DropdownMenuItem(
                    text = { Text("Ответить") },
                    onClick = { menu = false; onReply(message) },
                )
                DropdownMenuItem(
                    text = { Text("Удалить") },
                    onClick = { menu = false; confirm = true },
                )
            }
        }
    }

    if (confirm) {
        AlertDialog(
            onDismissRequest = { confirm = false },
            title = { Text("Удалить сообщение?") },
            text = { Text("Оно исчезнет и у собеседника.") },
            confirmButton = {
                TextButton(onClick = { confirm = false; onDelete(message) }) { Text("Удалить") }
            },
            dismissButton = {
                TextButton(onClick = { confirm = false }) { Text("Отмена") }
            },
        )
    }
}

/** Фото сообщения: пока грузится — серая плашка, ошибка — подпись. */
@Composable
private fun PhotoContent(path: String?, failed: Boolean) {
    val bitmap = remember(path) {
        path?.takeIf { it.isNotEmpty() }?.let { BitmapFactory.decodeFile(it) }
    }
    when {
        bitmap != null -> Image(
            bitmap = bitmap.asImageBitmap(),
            contentDescription = "Фото",
            contentScale = ContentScale.Crop,
            modifier = Modifier
                .widthIn(max = 296.dp)
                .heightIn(min = 120.dp, max = 380.dp)
                .clip(RoundedCornerShape(12.dp)),
        )
        failed -> Text("фото недоступно", color = Muted, fontSize = 12.sp)
        else -> Box(
            modifier = Modifier
                .width(220.dp)
                .height(150.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(Ink.copy(alpha = 0.06f)),
            contentAlignment = Alignment.Center,
        ) { Text("фото…", color = Muted, fontSize = 12.sp) }
    }
}

/** Нижнее меню: два раздела — переписка и музыка. */
@Composable
internal fun BottomBar(tab: String, onTab: (String) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth()
            .background(Panel)
            .padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.SpaceEvenly,
    ) {
        TabItem("Чаты", Icons.Outlined.ChatBubbleOutline, tab == "chats") { onTab("chats") }
        TabItem("Музыка", Icons.Outlined.LibraryMusic, tab == "music") { onTab("music") }
    }
}

@Composable
private fun TabItem(label: String, icon: ImageVector, active: Boolean, onClick: () -> Unit) {
    Column(
        modifier = Modifier
            .clip(RoundedCornerShape(Radius.field))
            .clickable(onClick = onClick)
            .padding(horizontal = 28.dp, vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Icon(
            icon,
            contentDescription = null,
            tint = if (active) Accent else Muted,
            modifier = Modifier.size(22.dp),
        )
        Text(
            label,
            color = if (active) Accent else Muted,
            fontSize = 11.sp,
            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
        )
    }
}
