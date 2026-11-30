package ru.dispersonality.client

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MusicTest {

    @Test
    fun durationFormatsMinutesAndSeconds() {
        assertEquals("0:00", formatDuration(0))
        assertEquals("0:07", formatDuration(7))
        assertEquals("0:59", formatDuration(59))
        assertEquals("1:00", formatDuration(60))
        assertEquals("3:59", formatDuration(239))
    }

    @Test
    fun durationAddsHoursPastAnHour() {
        assertEquals("1:00:00", formatDuration(3_600))
        assertEquals("1:01:01", formatDuration(3_661))
        assertEquals("2:03:04", formatDuration(7_384))
    }

    @Test
    fun durationSurvivesBadInput() {
        assertEquals("0:00", formatDuration(-5))
        assertEquals("24:00:00", formatDuration(Int.MAX_VALUE))
    }

    @Test
    fun trackIsPlayableWhenIdentifyable() {
        // VK часто отдаёт трек без прямой ссылки: её можно получить заново.
        assertTrue(TrackRow(1, 2, "Кино", "Звезда", 245, "").playable)
        assertFalse(TrackRow(0, 0, "", "", 0, "").playable)
        assertTrue(TrackRow(1, 2, "", "", 0, "https://a/1.mp3").playable)
    }

    @Test
    fun headingKeepsArtistWhenPresent() {
        assertEquals("Кино — Звезда по имени Солнце", TrackRow(1, 2, "Кино", "Звезда по имени Солнце", 1, "").heading)
        assertEquals("Без исполнителя", TrackRow(1, 2, "", "Без исполнителя", 1, "").heading.trim())
    }

    @Test
    fun tokenExtractedFromRedirectFragment() {
        val url = "https://oauth.vk.com/blank.html#access_token=vk1.a.ABC-123&expires_in=0&user_id=7"
        assertEquals("vk1.a.ABC-123", extractVkToken(url))
        // Токен приходит закодированным и с символами, которые нельзя терять.
        assertEquals("vk1.a.a/b", extractVkToken("https://oauth.vk.com/blank.html#access_token=vk1.a.a%2Fb&x=1"))
    }

    @Test
    fun tokenIsNullForOtherUrls() {
        assertNull(extractVkToken(null))
        assertNull(extractVkToken(""))
        assertNull(extractVkToken("https://oauth.vk.com/blank.html#error=access_denied"))
        assertNull(extractVkToken("https://oauth.vk.com/blank.html#access_token="))
        assertNull(extractVkToken("https://oauth.vk.com/blank.html#expires_in=0&user_id=7"))
    }
}
