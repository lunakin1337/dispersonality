package ru.dispersonality.client

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.dispersonality_ffi.ProfileReport
import uniffi.dispersonality_ffi.analyzeExport
import uniffi.dispersonality_ffi.report
import uniffi.dispersonality_ffi.setOptout

// Палитра строго из docs/skills/design-theme.md: фон, акцент, второй акцент.
private val Bg = Color(0xFF0A1430)
private val Accent = Color(0xFF0297DE)
private val Second = Color(0xFFFC734D)
private val Ink = Color(0xFFFFFFFF)

private val MetricLabels = listOf(
    "длина сообщения",
    "разброс длины",
    "сообщений в день",
    "доля ночных",
    "TTR",
    "слов в предложении",
)

class MainActivity : ComponentActivity() {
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
            val current = report
            if (current != null) {
                item { SummaryCard(current) }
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

@Composable
private fun Header() {
    Column {
        Text(
            "dispersonality",
            color = Accent,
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
private fun ImportCard(
    days: Int,
    onDays: (Int) -> Unit,
    busy: Boolean,
    status: String,
    onPick: () -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Card {
        SectionTitle("1. Экспорт Telegram Desktop")
        Text(
            "Настройки → Экспорт данных → JSON. Выберите result.json — файл читается здесь же, наружу не отправляется.",
            color = Ink.copy(alpha = 0.7f),
            fontSize = 13.sp,
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box {
                TextButton(onClick = { open = true }) {
                    Text("окно: $days дн.", color = Accent)
                }
                DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                    listOf(7, 30, 90).forEach { value ->
                        DropdownMenuItem(
                            text = { Text("$value дней") },
                            onClick = {
                                onDays(value)
                                open = false
                            },
                        )
                    }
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
                    val fraction = if (max > 0.0) (kotlin.math.abs(value) / max).toFloat() else 0f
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
