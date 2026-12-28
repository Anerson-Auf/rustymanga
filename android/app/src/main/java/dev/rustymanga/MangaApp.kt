package dev.rustymanga

import android.app.Application
import android.content.Context
import coil.ImageLoader
import coil.ImageLoaderFactory
import coil.disk.DiskCache
import coil.memory.MemoryCache
import kotlinx.coroutines.MainScope

class MangaApp : Application(), ImageLoaderFactory {
    val updates by lazy { AppUpdates(this, MainScope()) }
    val core by lazy { uniffi.rustymanga_mobile.Mobile(filesDir.absolutePath) }
    val library by lazy { Library(this) }
    val vault by lazy { Vault(this) }
    val pages by lazy { PageImages(this) }

    companion object {
        @JvmStatic private external fun initializeTls(context: Context)
    }

    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        Languages.refresh(this)
    }

    override fun onCreate() {
        super.onCreate()
        Languages.refresh(this)
        System.loadLibrary("rustymanga_mobile")
        initializeTls(this)
    }

    override fun newImageLoader() = ImageLoader.Builder(this)
        .memoryCache { MemoryCache.Builder(this).maxSizePercent(0.08).build() }
        .diskCache {
            DiskCache.Builder().directory(cacheDir.resolve("covers"))
                .maxSizeBytes(48L * 1024 * 1024).build()
        }
        .respectCacheHeaders(false)
        .build()
}
