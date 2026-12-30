package com.dennis.rustynotes

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.core.content.IntentCompat
import java.io.File
import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject

/** Writes down what another app shares, in a folder that shared.rs reads. */
object Shared {
  /** Longer texts than this aren't notes. */
  private const val MAX_TEXT = 1_000_000

  fun isShare(intent: Intent) =
    (intent.action == Intent.ACTION_SEND || intent.action == Intent.ACTION_SEND_MULTIPLE) &&
      // Opening the app from the recent ones brings back what was shared last.
      intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0

  /** Reads files, so not on the main thread. */
  fun save(context: Context, intent: Intent) {
    val shared = File(context.dataDir, "shared")
    val folder = File(shared, "${System.currentTimeMillis()}.part")
    if (!folder.mkdirs()) throw IOException("could not make $folder")

    val pictures = JSONArray()
    val texts = mutableListOf<String>()
    var missed = 0
    for ((index, uri) in files(intent).withIndex()) {
      try {
        if (!isFromOtherApp(context, uri)) throw IOException("not from another app")
        val type = context.contentResolver.getType(uri) ?: intent.type ?: ""
        if (type.startsWith("text/")) {
          texts.add(text(context.contentResolver, uri))
        } else {
          pictures.put(picture(context.contentResolver, uri, type, folder, index))
        }
      } catch (e: Exception) {
        Log.w("RustyNotes", "could not read what was shared", e)
        missed += 1
      }
    }
    intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.let { texts.add(0, it.toString()) }
    val title = intent.getCharSequenceExtra(Intent.EXTRA_SUBJECT) ?: intent.getCharSequenceExtra(Intent.EXTRA_TITLE)
    val share = JSONObject()
      .put("title", title?.toString() ?: "")
      .put("text", texts.joinToString("\n\n"))
      .put("pictures", pictures)
      .put("missed", missed)
    File(folder, "share.json").writeText(share.toString())
    // With this name it is complete.
    if (!folder.renameTo(File(shared, folder.nameWithoutExtension))) throw IOException("could not rename $folder")
  }

  private fun files(intent: Intent): List<Uri> =
    if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
      IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java) ?: emptyList()
    } else {
      listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
    }

  /** Another app could name a file of this one, to have it copied into a note. */
  private fun isFromOtherApp(context: Context, uri: Uri) =
    uri.scheme == ContentResolver.SCHEME_CONTENT && uri.authority?.contains(context.packageName) == false

  private fun text(files: ContentResolver, uri: Uri): String {
    val stream = files.openInputStream(uri) ?: throw IOException("no file")
    stream.bufferedReader().use { reader ->
      val text = StringBuilder()
      val part = CharArray(8192)
      while (true) {
        val count = reader.read(part)
        if (count < 0) return text.toString()
        text.appendRange(part, 0, count)
        if (text.length > MAX_TEXT) throw IOException("too long")
      }
    }
  }

  /** Copies the picture, and returns the name of the copy. */
  private fun picture(files: ContentResolver, uri: Uri, type: String, folder: File, index: Int): String {
    // The page can't show the format of many phone cameras.
    if (type.startsWith("image/hei") && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      val bitmap = ImageDecoder.decodeBitmap(ImageDecoder.createSource(files, uri)) { decoder, _, _ ->
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
      }
      File(folder, "$index.jpg").outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 90, it) }
      return "$index.jpg"
    }
    val known = MimeTypeMap.getSingleton().getExtensionFromMimeType(type)
    val extension = known ?: MimeTypeMap.getFileExtensionFromUrl(uri.toString())
    val stream = files.openInputStream(uri) ?: throw IOException("no file")
    stream.use { from -> File(folder, "$index.$extension").outputStream().use { from.copyTo(it) } }
    return "$index.$extension"
  }
}
