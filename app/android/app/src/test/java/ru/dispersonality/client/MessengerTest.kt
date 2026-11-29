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
}
