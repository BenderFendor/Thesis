package dev.thesis.scoop

import android.content.Context
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequest
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit

/**
 * Refreshes news while the app is out of sight: once an hour, on a network, with the battery
 * not low. Runs in the app's server when the process has one (its jobs pause in the
 * background), else with no server (src-tauri/src/background.rs).
 */
class RefreshWorker(context: Context, params: WorkerParameters) : Worker(context, params) {
  override fun doWork(): Result {
    // WorkManager can start the process without the activity, which loads the library.
    System.loadLibrary("scoop_app_lib")
    val refreshed = refreshNews(
      applicationContext.dataDir.absolutePath,
      applicationContext.cacheDir.absolutePath,
    )
    return if (refreshed) Result.success() else Result.retry()
  }

  private external fun refreshNews(dataDir: String, cacheDir: String): Boolean

  companion object {
    private const val NAME = "news-refresh"

    /** Schedule the hourly refresh; one already scheduled is kept. */
    fun schedule(context: Context) {
      val constraints = Constraints.Builder()
        .setRequiredNetworkType(NetworkType.CONNECTED)
        .setRequiresBatteryNotLow(true)
        .build()
      // The Java builder: work-runtime's inline Kotlin builder needs JVM target 11.
      val request = PeriodicWorkRequest.Builder(RefreshWorker::class.java, 1, TimeUnit.HOURS)
        .setConstraints(constraints)
        .build()
      WorkManager.getInstance(context)
        .enqueueUniquePeriodicWork(NAME, ExistingPeriodicWorkPolicy.KEEP, request)
    }
  }
}
