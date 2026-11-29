package ru.dispersonality.client

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MessengerTest {

    @Test
    fun clockOfIsEmptyForUnknownTime() {
        assertEquals("", clockOf(0))
        assertEquals("", clockOf(-5))
    }

    @Test
    fun clockOfFormatsUnixSeconds() {
        val text = clockOf(1_700_000_000, nowMillis = 1_700_000_000_000)
        assertTrue("ожидали ЧЧ:ММ, получили «$text»", Regex("""\d{2}:\d{2}""").matches(text))
    }

    @Test
    fun clockOfShowsDateForOtherDays() {
        val text = clockOf(1_700_000_000, nowMillis = 1_700_000_000_000 + 3 * 86_400_000)
        assertTrue("ожидали ДД.ММ, получили «$text»", Regex("""\d{2}\.\d{2}""").matches(text))
    }

    @Test
    fun avatarLetterFallsBackForEmptyTitle() {
        assertEquals("А", avatarLetter("алиса"))
        assertEquals("?", avatarLetter("   "))
    }

    @Test
    fun chatEntryKeepsKeyAndLastText() {
        val chat = ChatEntry(key = "Channel:42", title = "Чат", lastText = "привет", lastWhen = 1_700_000_000)
        assertEquals("Channel:42", chat.key)
        assertEquals("привет", chat.lastText)
        assertEquals(0, chat.unread)
    }

    @Test
    fun chatEntryCarriesUnreadCount() {
        val chat = ChatEntry(key = "User:7", title = "Чат", lastText = "", lastWhen = 0, unread = 12)
        assertEquals(12, chat.unread)
    }

    @Test
    fun messageEntryDistinguishesOwnMessages() {
        val mine = MessageEntry(id = 1, outgoing = true, whenUnix = 0, text = "ок")
        val theirs = MessageEntry(id = 2, outgoing = false, whenUnix = 0, text = "ага")
        assertTrue(mine.outgoing)
        assertEquals(false, theirs.outgoing)
    }

    @Test
    fun chatEntryWithoutPhotoFallsBackToLetter() {
        val chat = ChatEntry(key = "User:7", title = "Алиса", lastText = "", lastWhen = 0)
        assertEquals("", chat.avatar)
        // Пустой путь и путь в никуда — оба дают букву, а не падение.
        assertEquals(null, avatarPhoto(""))
        assertEquals(null, avatarPhoto("/nonexistent/avatar.jpg"))
        assertEquals("А", avatarLetter(chat.title))
    }

    @Test
    fun clearUnreadZeroesOnlyOpenedChat() {
        val chats = listOf(
            ChatEntry(key = "User:7", title = "Алиса", lastText = "привет", lastWhen = 10, unread = 3),
            ChatEntry(key = "User:8", title = "Боб", lastText = "ну?", lastWhen = 9, unread = 5),
            ChatEntry(key = "Channel:1", title = "Канал", lastText = "", lastWhen = 8, unread = 0),
        )
        val opened = clearUnread(chats, "User:7")
        assertEquals(0, opened[0].unread)
        assertEquals(5, opened[1].unread)
        assertEquals(0, opened[2].unread)
        // Остальные поля не теряются при копировании.
        assertEquals("привет", opened[0].lastText)
        assertEquals(10L, opened[0].lastWhen)
        // Неизвестный ключ ничего не ломает.
        assertEquals(listOf(3, 5, 0), clearUnread(chats, "User:999").map { it.unread })
    }
}
