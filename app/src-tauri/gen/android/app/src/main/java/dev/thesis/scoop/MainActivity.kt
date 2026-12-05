package dev.thesis.scoop

import android.os.Bundle
import android.system.Os
import androidx.activity.enableEdgeToEdge
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // Android gives app processes no HOME. hf-hub, which downloads the search model, panics
    // without one even though the app passes its own model cache directory.
    if (Os.getenv("HOME") == null) {
      Os.setenv("HOME", filesDir.absolutePath, false)
    }
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    hideStatusBar()
    RefreshWorker.schedule(this)
  }

  // Android shows the bars again after dialogs, the recents screen and other apps.
  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    if (hasFocus) {
      hideStatusBar()
    }
  }

  // The app reads full screen like other news and video apps: no status bar, which a
  // swipe down from the top edge shows for a moment. The gesture bar stays.
  private fun hideStatusBar() {
    val controller = WindowCompat.getInsetsController(window, window.decorView)
    controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    controller.hide(WindowInsetsCompat.Type.statusBars())
  }
}
