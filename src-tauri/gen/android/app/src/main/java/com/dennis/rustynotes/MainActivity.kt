package com.dennis.rustynotes

import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import android.util.Log
import android.view.View
import android.webkit.WebView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.annotation.Keep
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.updatePadding
import kotlin.concurrent.thread

class MainActivity : TauriActivity() {
  private var page: WebView? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // Android draws the app behind the status bar, the navigation bar and the
    // keyboard. The page is kept clear of all three.
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val covered = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime()
      )
      view.updatePadding(covered.left, covered.top, covered.right, covered.bottom)
      WindowInsetsCompat.CONSUMED
    }
    colourBars()
    // Or it is the same one again, after the system ended the app.
    if (savedInstanceState == null) receive(intent)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    receive(intent)
  }

  // Takes what another app shares. See shared.rs and share.rs for the rest.
  private fun receive(intent: Intent) {
    if (!Shared.isShare(intent)) return
    thread {
      try {
        Shared.save(applicationContext, intent)
      } catch (e: Exception) {
        Log.e("RustyNotes", "could not take what was shared", e)
        runOnUiThread { say(getString(R.string.share_failed)) }
      }
      // A page that isn't ready yet looks by itself once it is.
      runOnUiThread { page?.evaluateJavascript("window.rustynotesShared && rustynotesShared()", null) }
    }
  }

  private fun say(message: String) = Toast.makeText(this, message, Toast.LENGTH_SHORT).show()

  // Goes back to the app before this one. Called from shared.rs.
  @Keep
  fun leave(message: String) {
    if (message.isNotEmpty()) say(message)
    moveTaskToBack(true)
  }

  // The page knows what is open, so it is asked first. See phone.rs.
  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    page = webView
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        webView.evaluateJavascript("window.rustynotesBack ? rustynotesBack() : false") { went ->
          // What the system does from the first screen: the app stays ready.
          if (went != "true") moveTaskToBack(true)
        }
      }
    })
  }

  // The app handles a change to or from dark mode itself, without a restart.
  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    enableEdgeToEdge()
    colourBars()
  }

  private fun colourBars() {
    findViewById<View>(android.R.id.content)
      .setBackgroundColor(ContextCompat.getColor(this, R.color.page))
  }
}
