package ru.dispersonality.client

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ExitToApp
import androidx.compose.material.icons.filled.Contacts
import androidx.compose.material.icons.filled.ExitToApp
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.NavigationDrawerItemDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Боковая панель как в Telegram: профиль сверху, разделы и вход в настройки. */
@Composable
internal fun AppDrawer(
    name: String,
    phone: String,
    contacts: Int,
    tab: String,
    version: String,
    onTab: (String) -> Unit,
    onContacts: () -> Unit,
    onSettings: () -> Unit,
) {
    ModalDrawerSheet(
        drawerContainerColor = Panel,
        drawerContentColor = Ink,
        modifier = Modifier.widthIn(max = 320.dp),
    ) {
        Column(Modifier.fillMaxHeight().padding(vertical = Gap.l)) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l, vertical = Gap.m),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Gap.m),
            ) {
                Avatar(title = name.ifEmpty { "Я" }, key = "me", sizeDp = 56)
                Column(Modifier.weight(1f)) {
                    Text(
                        name.ifEmpty { "Мой профиль" },
                        color = Ink,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        phone.ifEmpty { "Telegram" },
                        color = Muted,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            HorizontalDivider(color = Ink.copy(alpha = 0.08f))
            DrawerRow("Чаты", Icons.Outlined.ChatBubbleOutline, tab == "chats") { onTab("chats") }
            DrawerRow("Музыка", Icons.Filled.MusicNote, tab == "music") { onTab("music") }
            DrawerRow("Контакты", Icons.Filled.Contacts, false) { onContacts() }
            DrawerRow("Настройки", Icons.Filled.Settings, false) { onSettings() }
            Spacer(Modifier.weight(1f))
            Text(
                "dispersonality $version",
                color = Muted,
                fontSize = 11.sp,
                modifier = Modifier.padding(horizontal = Gap.l, vertical = Gap.s),
            )
        }
    }
}

@Composable
private fun DrawerRow(
    label: String,
    icon: ImageVector,
    selected: Boolean,
    onClick: () -> Unit,
) {
    NavigationDrawerItem(
        label = { Text(label, fontSize = 15.sp) },
        icon = { Icon(icon, contentDescription = null, modifier = Modifier.size(20.dp)) },
        selected = selected,
        onClick = onClick,
        colors = NavigationDrawerItemDefaults.colors(
            selectedContainerColor = Accent.copy(alpha = 0.22f),
            unselectedContainerColor = Color.Transparent,
            selectedTextColor = Ink,
            unselectedTextColor = Ink.copy(alpha = 0.86f),
            selectedIconColor = Accent,
            unselectedIconColor = Muted,
        ),
        modifier = Modifier.padding(horizontal = Gap.s, vertical = 1.dp),
    )
}

/** Профиль чата или свой: фото, имя, @username, кнопка «Написать». */
@Composable
internal fun ProfileScreen(
    chat: ChatEntry?,
    phone: String,
    onBack: () -> Unit,
    onWrite: (ChatEntry) -> Unit,
) {
    val kind = when (chat?.kind) {
        "group" -> "группа"
        "channel" -> "канал"
        "community" -> "сообщество"
        "user" -> "контакт"
        else -> ""
    }
    Column(Modifier.fillMaxSize().background(Bg)) {
        ScreenHeader(
            title = if (chat == null) "Мой профиль" else "Профиль",
            subtitle = if (chat == null) "Telegram" else kind,
            leading = {
                IconAction(
                    icon = Icons.AutoMirrored.Filled.ArrowBack,
                    description = "Назад",
                    onClick = onBack,
                )
            },
        )
        Column(
            modifier = Modifier.fillMaxWidth().verticalScroll(rememberScrollState())
                .padding(horizontal = Gap.l),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(Gap.m),
        ) {
            Box(Modifier.padding(top = Gap.l)) {
                Avatar(
                    title = chat?.title ?: "Я",
                    key = chat?.key ?: "me",
                    sizeDp = 96,
                    photo = chat?.avatar ?: "",
                )
            }
            Text(
                chat?.title ?: "Мой профиль",
                color = Ink,
                fontSize = 21.sp,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
            )
            val username = chat?.username.orEmpty()
            if (username.isNotEmpty()) {
                Text("@$username", color = Accent, fontSize = 14.sp)
            }
            Text(
                if (chat == null) phone.ifEmpty { "номер не сохранён" } else kind,
                color = Muted,
                fontSize = 12.sp,
            )
            if (chat != null) {
                Button(
                    onClick = { onWrite(chat) },
                    colors = ButtonDefaults.buttonColors(containerColor = Accent, contentColor = Bg),
                    modifier = Modifier.fillMaxWidth().padding(top = Gap.s),
                ) {
                    Text("Написать сообщение")
                }
                Text(
                    if (chat.lastText.isEmpty()) "переписки пока нет" else "Последнее: ${chat.lastText}",
                    color = Muted,
                    fontSize = 12.sp,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )
            } else {
                Text(
                    "Аватар и описание берутся из Telegram при входе; редактирование появится позже.",
                    color = Muted,
                    fontSize = 12.sp,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

/** Контакты — личные чаты из Telegram, а не группы и каналы. */
@Composable
internal fun ContactsScreen(
    chats: List<ChatEntry>,
    onBack: () -> Unit,
    onOpen: (ChatEntry) -> Unit,
    onProfile: (ChatEntry) -> Unit,
) {
    val people = chats.filter { it.isUser }.sortedBy { it.title.lowercase() }
    Column(Modifier.fillMaxSize().background(Bg)) {
        ScreenHeader(
            title = "Контакты",
            subtitle = "${people.size} человек",
            leading = {
                IconAction(
                    icon = Icons.AutoMirrored.Filled.ArrowBack,
                    description = "Назад",
                    onClick = onBack,
                )
            },
        )
        if (people.isEmpty()) {
            EmptyState(
                icon = Icons.Filled.Person,
                title = "Контактов нет",
                body = "Личные чаты появятся здесь после первой переписки.",
            )
        } else {
            LazyColumn(Modifier.fillMaxSize()) {
                items(people, key = { it.key }) { person ->
                    Row(
                        modifier = Modifier.fillMaxWidth()
                            .clickable { onOpen(person) }
                            .padding(horizontal = Gap.l, vertical = Gap.m),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(Gap.m),
                    ) {
                        Avatar(title = person.title, key = person.key, photo = person.avatar)
                        Column(Modifier.weight(1f)) {
                            Text(
                                person.title,
                                color = Ink,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                if (person.username.isEmpty()) "личный чат" else "@${person.username}",
                                color = Muted,
                                fontSize = 12.sp,
                            )
                        }
                        TextButton(onClick = { onProfile(person) }) { Text("Профиль") }
                    }
                    HorizontalDivider(color = Ink.copy(alpha = 0.06f))
                }
            }
        }
    }
}

/** Настройки: аккаунт, API, VK, версия и выход. */
@Composable
internal fun SettingsScreen(
    phone: String,
    apiId: String,
    version: String,
    vkConnected: Boolean,
    onBack: () -> Unit,
    onLogout: () -> Unit,
    onVkLogout: () -> Unit,
) {
    Column(Modifier.fillMaxSize().background(Bg)) {
        ScreenHeader(
            title = "Настройки",
            subtitle = "dispersonality $version",
            leading = {
                IconAction(
                    icon = Icons.AutoMirrored.Filled.ArrowBack,
                    description = "Назад",
                    onClick = onBack,
                )
            },
        )
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
            SettingRow("Аккаунт Telegram", phone.ifEmpty { "не сохранён" })
            SettingRow("API ID", apiId.ifEmpty { "не задан" })
            SettingRow("VK Music", if (vkConnected) "токен сохранён" else "не подключён")
            if (vkConnected) {
                TextButton(
                    onClick = onVkLogout,
                    modifier = Modifier.padding(horizontal = Gap.m),
                ) { Text("Выйти из VK Music", color = Warn) }
            }
            SettingRow("Версия", version)
            HorizontalDivider(color = Ink.copy(alpha = 0.08f))
            Row(
                modifier = Modifier.fillMaxWidth()
                    .clickable(onClick = onLogout)
                    .padding(horizontal = Gap.l, vertical = Gap.l),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Gap.m),
            ) {
                Icon(Icons.AutoMirrored.Filled.ExitToApp, contentDescription = null, tint = Warn)
                Text("Выйти из Telegram", color = Warn, fontSize = 15.sp)
            }
            Text(
                "Сырой текст сообщений не покидает устройство: он живёт в памяти " +
                    "клиента и не пишется в базу, логи или сеть.",
                color = Muted,
                fontSize = 11.sp,
                modifier = Modifier.padding(Gap.l),
            )
            Spacer(Modifier.height(Gap.xl))
        }
    }
}

@Composable
private fun SettingRow(label: String, value: String) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Gap.l, vertical = Gap.m),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = Ink, fontSize = 15.sp, modifier = Modifier.weight(1f))
        Text(value, color = Muted, fontSize = 13.sp)
    }
    HorizontalDivider(color = Ink.copy(alpha = 0.06f))
}
