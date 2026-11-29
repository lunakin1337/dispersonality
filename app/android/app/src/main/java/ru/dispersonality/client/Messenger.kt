package ru.dispersonality.client

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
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
import androidx.compose.ui.layout.ContentScale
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
)

/** Открыли чат — его счётчик непрочитанных гаснет, остальные не трогаем. */
internal fun clearUnread(chats: List<ChatEntry>, key: String): List<ChatEntry> =
    chats.map { if (it.key == key && it.unread != 0) it.copy(unread = 0) else it }

/// Сообщение диалога для отрисовки (ADR 0016).
internal data class MessageEntry(
    val id: Int,
    val outgoing: Boolean,
    val whenUnix: Long,
    val text: String,
)

internal fun uniffi.dispersonality_ffi.LiveChat.toEntry() =
    ChatEntry(
        key = key,
        title = title,
        lastText = lastText,
        lastWhen = lastWhen,
        unread = unread,
        avatar = avatar,
    )

internal fun uniffi.dispersonality_ffi.LiveMessage.toEntry() =
    MessageEntry(id = id, outgoing = outgoing, whenUnix = whenUnix, text = text)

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
    Color(0xFFE0A82E),
    Color(0xFFE0662E),
    Color(0xFF8E5BD9),
    Color(0xFF2AA6A6),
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
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "dispersonality",
                color = Ink,
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.weight(1f),
            )
            Text(
                if (busy) "…" else "⟳",
                color = Accent,
                fontSize = 22.sp,
                modifier = Modifier.clickable(enabled = !busy) { onRefresh() },
            )
        }
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            singleLine = true,
            placeholder = { Text("Поиск", fontSize = 14.sp) },
            shape = RoundedCornerShape(22.dp),
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
        )
        if (offline) {
            Surface(
                color = Accent.copy(alpha = 0.14f),
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier.fillMaxWidth().padding(16.dp).clickable(onClick = onLogin),
            ) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text("Войти в Telegram", color = Ink, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                    Text(
                        "чаты появятся здесь после входа по номеру",
                        color = Ink.copy(alpha = 0.65f),
                        fontSize = 13.sp,
                    )
                }
            }
        }
        if (shown.isEmpty() && !offline) {
            Text(
                if (busy) "загружаю диалоги…" else "Пока пусто — нажмите ⟳ наверху.",
                color = Ink.copy(alpha = 0.55f),
                fontSize = 13.sp,
                modifier = Modifier.padding(16.dp),
            )
        }
        LazyColumn(Modifier.weight(1f)) {
            items(shown, key = { it.key }) { chat ->
                ChatLine(chat) { onOpen(chat) }
            }
        }
        if (status.isNotEmpty()) {
            Text(
                status,
                color = Second,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
            )
        }
    }
}

@Composable
private fun ChatLine(chat: ChatEntry, onClick: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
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
                Text(clockOf(chat.lastWhen), color = Ink.copy(alpha = 0.45f), fontSize = 11.sp)
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    chat.lastText.ifEmpty { "—" },
                    color = Ink.copy(alpha = 0.6f),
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
                            color = Color.White,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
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
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                "‹",
                color = Accent,
                fontSize = 30.sp,
                modifier = Modifier.clickable { onBack() },
            )
            Avatar(title = title, key = chatKey, sizeDp = 36, photo = avatar)
            Column(Modifier.weight(1f)) {
                Text(
                    title,
                    color = Ink,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    if (busy) "обновляю…" else "Telegram",
                    color = Ink.copy(alpha = 0.5f),
                    fontSize = 11.sp,
                )
            }
            Text(
                "⟳",
                color = Accent,
                fontSize = 20.sp,
                modifier = Modifier.clickable(enabled = !busy) { onRefresh() },
            )
        }
        if (busy && messages.isEmpty()) {
            Text(
                "читаю историю…",
                color = Ink.copy(alpha = 0.55f),
                fontSize = 13.sp,
                modifier = Modifier.padding(16.dp),
            )
        }
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f).padding(horizontal = 10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
            contentPadding = PaddingValues(vertical = 10.dp),
        ) {
            items(messages, key = { it.id }) { message -> Bubble(message) }
        }
        if (status.isNotEmpty()) {
            Text(
                status,
                color = Second,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 4.dp),
            )
        }
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = draft,
                onValueChange = onDraft,
                modifier = Modifier.weight(1f),
                placeholder = { Text("Сообщение") },
                maxLines = 5,
                shape = RoundedCornerShape(22.dp),
            )
            Button(
                onClick = onSend,
                enabled = !busy && draft.isNotBlank(),
                shape = CircleShape,
                colors = ButtonDefaults.buttonColors(containerColor = Accent),
                modifier = Modifier.size(48.dp),
                contentPadding = PaddingValues(0.dp),
            ) {
                Text("➤", color = Ink, fontSize = 16.sp)
            }
        }
    }
}

@Composable
private fun Bubble(message: MessageEntry) {
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = if (message.outgoing) Arrangement.End else Arrangement.Start,
    ) {
        Surface(
            color = if (message.outgoing) Accent.copy(alpha = 0.28f) else Ink.copy(alpha = 0.08f),
            shape = RoundedCornerShape(16.dp),
            modifier = Modifier.widthIn(max = 310.dp),
        ) {
            Row(
                Modifier.padding(start = 12.dp, end = 10.dp, top = 8.dp, bottom = 6.dp),
                verticalAlignment = Alignment.Bottom,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(message.text.ifEmpty { "—" }, color = Ink, fontSize = 15.sp, lineHeight = 20.sp)
                Text(
                    clockOf(message.whenUnix) + if (message.outgoing) " ✓✓" else "",
                    color = Ink.copy(alpha = 0.45f),
                    fontSize = 10.sp,
                )
            }
        }
    }
}

/** Нижнее меню: чаты — главный экран, анализ — отдельная вкладка. */
@Composable
internal fun BottomBar(tab: String, onTab: (String) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth()
            .background(Ink.copy(alpha = 0.05f))
            .padding(vertical = 8.dp),
        horizontalArrangement = Arrangement.SpaceEvenly,
    ) {
        TabItem("▤  Чаты", tab == "chats") { onTab("chats") }
        TabItem("◧  Анализ", tab == "analysis") { onTab("analysis") }
    }
}

@Composable
private fun TabItem(label: String, active: Boolean, onClick: () -> Unit) {
    Text(
        label,
        color = if (active) Accent else Ink.copy(alpha = 0.5f),
        fontSize = 14.sp,
        fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
        modifier = Modifier.clickable(onClick = onClick).padding(horizontal = 28.dp, vertical = 6.dp),
    )
}
