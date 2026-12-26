package dev.rustymanga

import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import java.util.concurrent.atomic.AtomicBoolean

class SiteTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    private fun browser(v: View): WebView? {
        if (v is WebView) return v
        if (v is ViewGroup) for (i in 0 until v.childCount) browser(v.getChildAt(i))?.let { return it }
        return null
    }

    @Test fun remangaLandingPage() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("remote") == "yes")
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        ui.onNodeWithContentDescription("Настройки").performClick()
        ui.onNodeWithText("Вход на сайтах").performClick()
        ui.onNodeWithText("ReManga").performClick()
        val ready = AtomicBoolean()
        ui.waitUntil(30000) {
            ui.runOnUiThread {
                val view = browser(ui.activity.window.decorView)
                if (view?.url?.startsWith("https://remanga.org/") == true) {
                    view.evaluateJavascript(SiteReady) { ready.set(it == "true") }
                }
            }
            if (!ready.get()) Thread.sleep(250)
            ready.get()
        }
        ui.onNodeWithText("Открыть в браузере").assertDoesNotExist()
        ui.onNodeWithContentDescription("Закрыть сайт").performClick()
        assertNull(m.sitePage)
    }
}
