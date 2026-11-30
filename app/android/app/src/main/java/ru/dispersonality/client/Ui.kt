package ru.dispersonality.client

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.Inbox
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Заголовок экрана: одна строка названия и необязательная подпись. */
@Composable
internal fun ScreenHeader(
    title: String,
    subtitle: String = "",
    leading: (@Composable () -> Unit)? = null,
    action: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l, vertical = Gap.m),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Gap.m),
    ) {
        leading?.invoke()
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = Type.screen, color = Ink)
            if (subtitle.isNotEmpty()) {
                Text(subtitle, style = Type.small, color = Muted)
            }
        }
        action?.invoke()
    }
}

/** Карточка-контейнер: единственный вид «приподнятой» поверхности. */
@Composable
internal fun Card(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    Surface(
        color = Panel,
        shape = RoundedCornerShape(Radius.card),
        modifier = modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(Gap.l), verticalArrangement = Arrangement.spacedBy(Gap.s), content = content)
    }
}

@Composable
internal fun PrimaryButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    Button(
        onClick = onClick,
        enabled = enabled,
        modifier = modifier.height(48.dp),
        shape = RoundedCornerShape(Radius.field),
        colors = ButtonDefaults.buttonColors(
            containerColor = Accent,
            contentColor = Bg,
            disabledContainerColor = Accent.copy(alpha = 0.35f),
            disabledContentColor = Bg.copy(alpha = 0.6f),
        ),
    ) {
        Text(label, fontSize = 15.sp, fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold)
    }
}

/**
 * Пустое состояние: что случилось, что делать дальше и одна кнопка.
 * Без шуток и без «Добро пожаловать».
 */
@Composable
internal fun EmptyState(
    icon: ImageVector,
    title: String,
    body: String,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
) {
    Column(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.xl, vertical = 40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Gap.m),
    ) {
        Icon(icon, contentDescription = null, tint = Muted, modifier = Modifier.size(36.dp))
        Text(title, style = Type.title, color = Ink)
        Text(body, style = Type.small, color = Muted)
        if (actionLabel != null && onAction != null) {
            PrimaryButton(actionLabel, onAction, Modifier.width(220.dp))
        }
    }
}

/** Ошибка с повтором: текст причины и одна кнопка. */
@Composable
internal fun ErrorState(message: String, onRetry: () -> Unit) {
    Column(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.xl, vertical = Gap.xl),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Gap.m),
    ) {
        Icon(Icons.Outlined.CloudOff, contentDescription = null, tint = Warn, modifier = Modifier.size(32.dp))
        Text("Не получилось", style = Type.title, color = Ink)
        Text(message, style = Type.small, color = Muted)
        TextButton(onClick = onRetry) {
            Icon(Icons.Filled.Refresh, contentDescription = null, tint = Accent, modifier = Modifier.size(18.dp))
            Text("  Повторить", color = Accent, fontSize = 14.sp)
        }
    }
}

/** Скелетон списка: держит высоту строк, чтобы экран не прыгал. */
@Composable
internal fun LoadingRows(rows: Int = 6) {
    Column(Modifier.fillMaxWidth()) {
        repeat(rows) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l, vertical = Gap.m),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Gap.m),
            ) {
                Box(Modifier.size(44.dp).background(Hairline, RoundedCornerShape(Radius.pill)))
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Gap.s)) {
                    Box(Modifier.fillMaxWidth(0.55f).height(12.dp).background(Hairline, RoundedCornerShape(4.dp)))
                    Box(Modifier.fillMaxWidth(0.8f).height(10.dp).background(Hairline, RoundedCornerShape(4.dp)))
                }
            }
        }
    }
}

/** Строка «подпись — значение» для экрана входа и плеера. */
@Composable
internal fun InfoRow(label: String, value: String) {
    Row(
        Modifier.fillMaxWidth().padding(vertical = 2.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, style = Type.small, color = Muted, modifier = Modifier.weight(1f))
        Text(value, style = Type.small, color = Ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** Кнопка-иконка 44×44: минимальная цель для пальца. */
@Composable
internal fun IconAction(
    icon: ImageVector,
    description: String,
    onClick: () -> Unit,
    enabled: Boolean = true,
    tint: androidx.compose.ui.graphics.Color = Accent,
) {
    Box(
        modifier = Modifier
            .size(44.dp)
            .background(if (enabled) Ink.copy(alpha = 0.04f) else androidx.compose.ui.graphics.Color.Transparent, RoundedCornerShape(Radius.pill))
            .clickable(enabled = enabled, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            icon,
            contentDescription = description,
            tint = if (enabled) tint else Muted.copy(alpha = 0.4f),
            modifier = Modifier.size(20.dp),
        )
    }
}

/** Пустая полка — общий значок для «здесь пока ничего нет». */
internal val EmptyShelfIcon: ImageVector = Icons.Outlined.Inbox
