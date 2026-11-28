package ru.dispersonality.client

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

/// Строка списка чатов для отрисовки (ADR 0016): живёт только в памяти.
internal data class ChatEntry(
    val key: String,
    val title: String,
    val lastText: String,
    val lastWhen: Long,
)

/// Сообщение диалога для отрисовки (ADR 0016).
internal data class MessageEntry(
    val id: Int,
    val outgoing: Boolean,
    val whenUnix: Long,
    val text: String,
)

internal fun uniffi.dispersonality_ffi.LiveChat.toEntry() =
    ChatEntry(key = key, title = title, lastText = lastText, lastWhen = lastWhen)

internal fun uniffi.dispersonality_ffi.LiveMessage.toEntry() =
    MessageEntry(id = id, outgoing = outgoing, whenUnix = whenUnix, text = text)

private val ClockFormat = DateTimeFormatter.ofPattern("HH:mm")

internal fun clockOf(epochSeconds: Long): String =
    if (epochSeconds <= 0) {
        ""
    } else {
        Instant.ofEpochSecond(epochSeconds).atZone(ZoneId.systemDefault()).format(ClockFormat)
    }

@Composable
internal fun MessengerEntryCard(onOpen: () -> Unit) {
    Surface(
        color = Accent.copy(alpha = 0.14f),
        shape = RoundedCornerShape(14.dp),
        modifier = Modifier.fillMaxWidth().clickable(onClick = onOpen),
    ) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    "3. Чаты Telegram",
                    color = Ink,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    "читать и писать прямо здесь",
                    color = Ink.copy(alpha = 0.6f),
                    fontSize = 12.sp,
                )
            }
            Text("открыть →", color = Accent, fontSize = 13.sp)
        }
    }
}

@Composable
internal fun MessengerScreen(
    chats: List<ChatEntry>,
    busy: Boolean,
    status: String,
    onRefresh: () -> Unit,
    onOpen: (ChatEntry) -> Unit,
    onBack: () -> Unit,
) {
    Column(
        Modifier.fillMaxSize().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                "чаты",
                color = Ink,
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.weight(1f),
            )
            Text(
                "обновить",
                color = Accent,
                fontSize = 13.sp,
                modifier = Modifier.padding(end = 14.dp).clickable(enabled = !busy) { onRefresh() },
            )
            Text("профиль", color = Ink.copy(alpha = 0.6f), fontSize = 13.sp, modifier = Modifier.clickable { onBack() })
        }
        if (chats.isEmpty()) {
            Text(
                if (busy) "загружаю диалоги…" else "Пока пусто — нажмите «обновить».",
                color = Ink.copy(alpha = 0.6f),
                fontSize = 13.sp,
            )
        }
        LazyColumn(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(chats, key = { it.key }) { chat ->
                ChatLine(chat) { onOpen(chat) }
            }
        }
        if (status.isNotEmpty()) {
            Text(status, color = Second, fontSize = 12.sp)
        }
    }
}

@Composable
private fun ChatLine(chat: ChatEntry, onClick: () -> Unit) {
    Surface(
        color = Ink.copy(alpha = 0.05f),
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick),
    ) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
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
                Text(clockOf(chat.lastWhen), color = Ink.copy(alpha = 0.4f), fontSize = 11.sp)
            }
            Text(
                chat.lastText.ifEmpty { "—" },
                color = Ink.copy(alpha = 0.6f),
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
internal fun DialogScreen(
    title: String,
    messages: List<MessageEntry>,
    draft: String,
    onDraft: (String) -> Unit,
    busy: Boolean,
    status: String,
    onSend: () -> Unit,
    onRefresh: () -> Unit,
    onBack: () -> Unit,
) {
    val listState = rememberLazyListState()
    LaunchedEffect(messages.size) {
        if (messages.isNotEmpty()) {
            listState.animateScrollToItem(messages.lastIndex)
        }
    }
    Column(
        Modifier.fillMaxSize().background(Bg).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("← назад", color = Accent, fontSize = 13.sp, modifier = Modifier.clickable { onBack() })
            Text(
                title,
                color = Ink,
                fontSize = 16.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f).padding(start = 12.dp),
            )
            Text(
                "обновить",
                color = Accent,
                fontSize = 13.sp,
                modifier = Modifier.clickable(enabled = !busy) { onRefresh() },
            )
        }
        if (busy && messages.isEmpty()) {
            Text("читаю историю…", color = Ink.copy(alpha = 0.6f), fontSize = 13.sp)
        }
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            items(messages, key = { it.id }) { message -> Bubble(message) }
        }
        if (status.isNotEmpty()) {
            Text(status, color = Second, fontSize = 12.sp)
        }
        Row(
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = draft,
                onValueChange = onDraft,
                modifier = Modifier.weight(1f),
                placeholder = { Text("сообщение") },
                maxLines = 5,
            )
            Button(onClick = onSend, enabled = !busy && draft.isNotBlank()) {
                Text("→")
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
            color = if (message.outgoing) Accent.copy(alpha = 0.25f) else Ink.copy(alpha = 0.07f),
            shape = RoundedCornerShape(12.dp),
            modifier = Modifier.widthIn(max = 300.dp),
        ) {
            Column(
                Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(message.text.ifEmpty { "—" }, color = Ink, fontSize = 14.sp)
                Text(clockOf(message.whenUnix), color = Ink.copy(alpha = 0.4f), fontSize = 10.sp)
            }
        }
    }
}
