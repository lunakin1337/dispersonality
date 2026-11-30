package ru.dispersonality.client

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// Палитра и шкалы — из docs/skills/design-theme.md. Новые цвета и размеры
// берутся отсюда, а не с потолка: приложение должно выглядеть собранным.

internal val Bg = Color(0xFF0A1430)
internal val Accent = Color(0xFF0297DE)
internal val Second = Color(0xFFFC734D)
internal val Ink = Color(0xFFFFFFFF)

/// Приподнятая поверхность: карточки, строка плеера.
internal val Panel = Color(0xFF13224A)
/// Линия-разделитель на тёмном фоне.
internal val Hairline = Color(0x14FFFFFF)
/// Текст второго уровня: подписи, время, метаданные.
internal val Muted = Color(0xB3FFFFFF)
/// Ошибки и предупреждения — теплее акцента, но не красный «светофор».
internal val Warn = Color(0xFFFFA57A)

/// Шкала отступов: только эти шаги, кратные 4.
internal object Gap {
    val xs = 4.dp
    val s = 8.dp
    val m = 12.dp
    val l = 16.dp
    val xl = 24.dp
}

internal object Radius {
    val card = 14.dp
    val field = 12.dp
    val pill = 999.dp
}

/// Шкала типографики: заголовок экрана, заголовок секции, текст, подпись.
internal object Type {
    val screen = TextStyle(fontSize = 24.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.4).sp)
    val title = TextStyle(fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    val body = TextStyle(fontSize = 15.sp, lineHeight = 21.sp)
    val small = TextStyle(fontSize = 13.sp, lineHeight = 18.sp)
    val caption = TextStyle(fontSize = 11.sp, fontWeight = FontWeight.Medium, letterSpacing = 0.6.sp)
}

private val Scheme = darkColorScheme(
    primary = Accent,
    onPrimary = Bg,
    secondary = Second,
    onSecondary = Bg,
    background = Bg,
    onBackground = Ink,
    surface = Panel,
    onSurface = Ink,
    surfaceVariant = Panel,
    onSurfaceVariant = Muted,
    outline = Hairline,
    error = Warn,
)

private val AppTypography = Typography(
    headlineSmall = Type.screen,
    titleMedium = Type.title,
    bodyLarge = Type.body,
    bodyMedium = Type.small,
    labelSmall = Type.caption,
)

@Composable
internal fun DispersionTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = Scheme, typography = AppTypography, content = content)
}
