package com.dennis.rustynotes

import android.content.res.Configuration
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.updatePadding

class MainActivity : TauriActivity() {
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
  }

  // The page knows what is open, so it is asked first. See phone.rs.
  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        android.util.Log.i("TMPBACK", "pressed")
        webView.evaluateJavascript("JSON.stringify(['.overflow-menu','.modal-overlay:not(.new-note)','.rn-panel .rn-close','.sidebar-search'].map(q=>(document.querySelector(q)||{}).outerHTML||'').concat(document.querySelector('.phone-bar').innerText))") { android.util.Log.i("TMPBACK", it.take(1500)) }
        webView.evaluateJavascript("window.rustynotesBack ? rustynotesBack() : false") { went ->
          android.util.Log.i("TMPBACK", "went $went")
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
