package dev.rustymanga

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import kotlinx.coroutines.*

internal const val UpdateInterval = 12 * 60 * 60 * 1000L
internal const val PeriodicUpdate = 1818
internal const val InitialUpdate = 1819

internal fun scheduleUpdates(context: Context, enabled: Boolean, initial: Boolean = false) {
    val scheduler = requireNotNull(context.getSystemService(JobScheduler::class.java))
    if (!enabled) {
        scheduler.cancel(PeriodicUpdate)
        scheduler.cancel(InitialUpdate)
        return
    }
    fun job(id: Int) = JobInfo.Builder(id, ComponentName(context, UpdateJob::class.java))
        .setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
        .setRequiresBatteryNotLow(true)
        .setRequiresStorageNotLow(true)
        .setPersisted(true)
    if (scheduler.getPendingJob(PeriodicUpdate) == null) {
        check(scheduler.schedule(job(PeriodicUpdate).setPeriodic(UpdateInterval).build()) == JobScheduler.RESULT_SUCCESS)
    }
    if (initial) check(scheduler.schedule(job(InitialUpdate).build()) == JobScheduler.RESULT_SUCCESS)
}

class UpdateJob : JobService() {
    private val tasks = mutableMapOf<Int, Job>()

    override fun onStartJob(params: JobParameters): Boolean {
        val updates = (application as MangaApp).updates
        if (!updates.autoDownload) return false
        tasks[params.jobId] = CoroutineScope(Dispatchers.Main).launch {
            val success = withTimeoutOrNull(5 * 60_000L) { updates.background() } ?: false
            tasks.remove(params.jobId)
            jobFinished(params, !success && updates.autoDownload)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        tasks.remove(params.jobId)?.cancel()
        return (application as MangaApp).updates.autoDownload
    }

    override fun onDestroy() {
        tasks.values.forEach { it.cancel() }
        super.onDestroy()
    }
}
