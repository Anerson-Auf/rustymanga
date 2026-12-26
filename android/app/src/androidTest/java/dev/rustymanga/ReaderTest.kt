package dev.rustymanga

import android.graphics.Bitmap
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.background
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ReaderTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    private fun capture(name: String) {
        if (InstrumentationRegistry.getArguments().getString("captures") != "yes") return
        val image = ui.onRoot().captureToImage().asAndroidBitmap()
        val preview = Bitmap.createScaledBitmap(image, 480, image.height * 480 / image.width, true)
        ui.activity.cacheDir.resolve("$name.png").outputStream().use {
            preview.compress(Bitmap.CompressFormat.PNG, 100, it)
        }
    }

    private fun model(): MangaModel {
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(15000) { m.shelf != null || m.initError }
        assertFalse("Rust core did not initialize", m.initError)
        return m
    }

    @Test fun loginRoutes() {
        fun checkRoute(url: String, expected: Route, origin: String = BuffHost) {
            assertEquals(expected, route(origin, android.net.Uri.parse(url)))
        }
        checkRoute("https://oauth.yandex.ru/authorize", Route.INTERNAL)
        checkRoute("https://passport.yandex.ru/auth", Route.INTERNAL)
        checkRoute("https://mangabuff.ru/login/callback/yandex", Route.INTERNAL)
        checkRoute(GoogleLogin, Route.GOOGLE)
        checkRoute("https://accounts.google.com/o/oauth2/auth", Route.GOOGLE)
        checkRoute("https://passport.yandex.ru/auth", Route.BLOCK, "remanga.org")
        for (bad in listOf("http://oauth.yandex.ru", "https://passport.yandex.ru.example.org/",
            "https://x@passport.yandex.ru/", "https://passport.yandex.ru:444/", "intent://login",
            "https://accounts.google.com.example.org", "https://example.org\\@mangabuff.ru/")) {
            checkRoute(bad, Route.BLOCK)
        }
    }

    @Test fun buffProfile() {
        val account = InstrumentationRegistry.getArguments().getString("account")
        org.junit.Assume.assumeTrue(account == "guest" || account == "yes" || account == "next")
        val m = model()
        val title = uniffi.rustymanga_mobile.Title("mangabuff", "/manga/laki-miya", "Лаки Мия",
            null, null, "https://mangabuff.ru/", null, null, null)
        ui.runOnIdle { m.book(title) }
        ui.waitUntil(35000) { !m.discovering }
        val s = requireNotNull(m.selection)
        val link = "https://mangabuff.ru/manga/laki-miya/1/17"
        val row = s.rows.first { r -> r.choices.any { it.link == link } }
        val choice = row.choices.first { it.link == link }
        ui.runOnIdle { m.open(row, choice.index, from = s) }
        ui.waitUntil(45000) { m.opening == null }
        if (account == "guest") {
            assertNull(m.reading)
            ui.onNodeWithText("Войти в MangaBuff").performClick()
            ui.waitUntil(20000) { m.buffSignedIn == false && m.sitePage?.url == BuffLogin }
            assertEquals(choice.index, m.sitePage?.edition)
            assertEquals(row, m.sitePage?.row)
        } else {
            assertTrue("No signed-in chapter", m.reading?.privatePage == true)
            assertEquals(choice.index, m.reading?.edition?.index)
            fun firstPage() {
                ui.waitUntil(30000) {
                    ui.onAllNodesWithContentDescription("Страница 1").fetchSemanticsNodes().isNotEmpty()
                }
            }
            firstPage()
            if (account == "next") {
                val previous = requireNotNull(m.reading)
                ui.onNodeWithContentDescription("Показать управление").performClick()
                ui.onNodeWithText("Глава 17 ·", substring = true).assertExists()
                ui.onNodeWithContentDescription("Следующая глава").performClick()
                ui.waitUntil(45000) { m.opening == null }
                val next = requireNotNull(m.reading)
                assertEquals("18", next.row.number)
                assertEquals("https://mangabuff.ru/manga/laki-miya/1/18", next.edition.link)
                assertEquals(0, next.page)
                ui.waitUntil(5000) { m.mark?.number == "18" }
                ui.onNodeWithText("Глава 18 ·", substring = true).assertIsDisplayed()
                ui.onNodeWithText("Глава 17 ·", substring = true).assertDoesNotExist()
                firstPage()
                assertFalse("Identical chapter manifests", previous.pages.urls == next.pages.urls)
                assertFalse("Same first image URL", previous.pages.urls.first() == next.pages.urls.first())
            }
        }
    }

    @Test fun loadingFrames() {
        ui.runOnUiThread {
            ui.activity.setContent {
                Box(Modifier.fillMaxSize().background(Bg), contentAlignment = Alignment.Center) {
                    RunningFox("Ищем главы…")
                }
            }
        }
        ui.onNodeWithText("Ищем главы…").assertExists()
        capture("loading")
        if (android.animation.ValueAnimator.areAnimatorsEnabled()) {
            val first = ui.onRoot().captureToImage().asAndroidBitmap()
            ui.waitUntil(3000) {
                !ui.onRoot().captureToImage().asAndroidBitmap().sameAs(first)
            }
        }
    }

    @Test fun navigation() {
        model()
        ui.onAllNodesWithText("Моё").onLast().performClick()
        ui.onNodeWithText("Закладки").performClick()
        capture("library")
        ui.onNodeWithText("История").performClick()
        ui.onNodeWithText("Каталог").performClick()
        ui.onNodeWithContentDescription("Фильтры").performClick()
        ui.onNodeWithText("Применить").assertExists()
        ui.onNodeWithText("Сбросить").performClick()
        ui.onNodeWithText("Применить").performClick()
        ui.onNodeWithContentDescription("Настройки").performClick()
        ui.onNodeWithText("Вход на сайтах").performClick()
        ui.onNodeWithText("MangaBuff").assertExists()
        ui.onNodeWithText("Закрыть").performClick()
        ui.activity.assets.open("reader.js").bufferedReader().use {
            assertTrue(it.readText().contains("function collectChapter()"))
        }
    }

    @Test fun publisherTeamAndAuthor() {
        org.junit.Assume.assumeTrue(InstrumentationRegistry.getArguments().getString("live") == "yes")
        val m = model()
        ui.waitUntil(30000) { !m.searching }
        val naruto = uniffi.rustymanga_mobile.Title("mangalib", "195--naruto", "Наруто",
            "Naruto", null, "https://mangalib.me/", "Манга", 1999, null)
        val catalogs = mutableSetOf<List<String>>()
        for ((role, id) in listOf("Издатель" to 165L, "Перевод" to 9L, "Автор и художник" to 74904L)) {
            ui.runOnIdle { m.book(naruto) }
            ui.waitUntil(30000) { m.details != null }
            val list = m.details!!.credits
            val index = list.indexOfFirst { it.id == id && it.role == role }
            assertTrue("No $role $id in the source metadata", index >= 0)
            val chosen = list[index]
            ui.onNodeWithText("Авторы, издатели и переводчики  ›").performClick()
            ui.onNodeWithTag("participants").performScrollToIndex(index)
            ui.onNodeWithText(chosen.name).performClick()
            ui.waitUntil(30000) { !m.searching && m.byline == chosen }
            assertTrue(m.results.any { it.key == naruto.key })
            assertTrue(m.results.all { it.site == chosen.site && !it.slug.startsWith("29916--") })
            assertTrue("Duplicate catalog for $role", catalogs.add(m.results.map { it.slug }))
            ui.onNodeWithText(chosen.name).assertExists()
            if (InstrumentationRegistry.getArguments().getString("captures") == "yes") {
                Thread.sleep(1500)
                capture("credit-$id")
            }
        }
    }

    @Test fun chapterArrows() {
        org.junit.Assume.assumeTrue(InstrumentationRegistry.getArguments().getString("arrows") == "yes")
        val m = model()
        val title = uniffi.rustymanga_mobile.Title("mangalib", "195--naruto", "Наруто",
            "Naruto", null, "https://mangalib.me/", "Манга", 1999, null)
        ui.runOnIdle { m.book(title) }
        ui.waitUntil(35000) { !m.discovering }
        val s = requireNotNull(m.selection)
        val pair = s.rows.zipWithNext().first { (a, b) ->
            a.number == "17" && b.number == "18" &&
                listOf(a, b).all { it.choices.any { c -> !c.locked } }
        }
        fun checkChapter(row: uniffi.rustymanga_mobile.Row) {
            ui.waitUntil(40000) { m.opening == null }
            assertEquals(row.number, m.reading?.row?.number)
            assertEquals(0, m.reading?.page)
            ui.waitUntil(30000) {
                m.mark?.number == row.number &&
                    ui.onAllNodesWithContentDescription("Страница 1").fetchSemanticsNodes().isNotEmpty()
            }
        }
        ui.runOnIdle { m.continuous = false; m.open(pair.first, from = s) }
        checkChapter(pair.first)
        val first = m.reading!!.pages.urls.first()
        ui.onNodeWithContentDescription("Показать управление").performClick()
        ui.onNodeWithContentDescription("Следующая глава").performClick()
        checkChapter(pair.second)
        assertFalse("Identical first page", first == m.reading!!.pages.urls.first())
        ui.onNodeWithText("Глава 18 ·", substring = true).assertIsDisplayed()
        ui.onNodeWithText("Страницы").performClick()
        ui.waitUntil(5000) { m.continuous }
        ui.onNodeWithContentDescription("Предыдущая глава").performClick()
        checkChapter(pair.first)
        ui.onNodeWithText("Глава 17 ·", substring = true).assertIsDisplayed()
        ui.onNodeWithText("Лента").performClick()
    }

    @Test fun liveReader() {
        org.junit.Assume.assumeTrue(InstrumentationRegistry.getArguments().getString("live") == "yes")
        val m = model()
        ui.waitUntil(30000) { !m.searching }
        Thread.sleep(2000)
        capture("home")
        assertTrue("No public titles", m.results.isNotEmpty())
        val item = m.results.firstOrNull { it.site == "mangalib" } ?: m.results.first()
        ui.runOnIdle { m.book(item) }
        ui.waitUntil(30000) { !m.discovering }
        capture("detail")
        val rows = m.selection!!.rows
        val row = rows.firstOrNull { it.choices.any { c -> !c.locked } }
        assertNotNull("No public chapters", row)
        ui.runOnIdle { m.continuous = false; m.open(row!!) }
        ui.waitUntil(40000) { m.opening == null }
        assertNotNull("Chapter did not open", m.reading)
        assertTrue(m.reading!!.pages.urls.size > 1)
        ui.waitUntil(30000) {
            ui.onAllNodesWithContentDescription("Страница 1").fetchSemanticsNodes().isNotEmpty()
        }
        capture("page")
        ui.onRoot().performTouchInput { click(center) }
        ui.waitUntil(5000) { m.reading?.page == 1 }
        ui.onNodeWithContentDescription("Показать управление").performClick()
        ui.onNodeWithText("2 / ${m.reading!!.pages.urls.size}").assertExists()
        Thread.sleep(1200)
        capture("reader")
        ui.onNodeWithContentDescription("Скрыть управление").performClick()
        ui.onRoot().performTouchInput { swipeRight() }
        ui.waitUntil(5000) { m.reading?.page == 0 }
        ui.onRoot().performTouchInput { longClick(center) }
        capture("beforeMode")
        ui.onNodeWithText("Страницы").performClick()
        ui.waitUntil(5000) {
            m.continuous && ui.onAllNodesWithText("Лента").fetchSemanticsNodes().isNotEmpty()
        }
        capture("afterMode")
        ui.onNodeWithText("Лента").assertExists()
        ui.onRoot().performTouchInput { click(center) }
        ui.waitUntil(5000) { m.reading?.page == 1 }
        ui.onNodeWithText("Лента").performClick()
        ui.waitUntil(5000) { !m.continuous }
        if (m.shelf?.pins?.none { it.title.key == item.key && it.page == 1 } == true) {
            ui.onNodeWithContentDescription("Добавить закладку").performClick()
            ui.waitUntil(5000) { m.shelf?.pins?.any { it.title.key == item.key && it.page == 1 } == true }
            ui.onNodeWithContentDescription("Удалить закладку").performClick()
            ui.waitUntil(5000) { m.shelf?.pins?.none { it.title.key == item.key && it.page == 1 } == true }
        }
        ui.onNodeWithContentDescription("К списку глав").performClick()
        ui.onNodeWithContentDescription("Назад").performClick()
        ui.onNodeWithText("Продолжить чтение").assertExists()
        capture("resume")
        ui.onNodeWithContentDescription("Продолжить").performClick()
        ui.waitUntil(30000) { m.reading?.page == 1 }
        ui.onNodeWithContentDescription("К списку глав").performClick()
        ui.waitUntil(30000) { !m.discovering }
        if (!m.details?.credits.isNullOrEmpty()) {
            val credit = m.details!!.credits.first()
            ui.onNodeWithText("Авторы, издатели и переводчики  ›").performClick()
            ui.onAllNodesWithText(credit.name)[0].performClick()
            ui.waitUntil(30000) { !m.searching }
            assertEquals(credit, m.byline)
            assertTrue(m.results.isNotEmpty() && m.results.all { it.site == credit.site })
            capture("byline")
        }
    }
}
