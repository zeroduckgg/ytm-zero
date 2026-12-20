package id.pribadi.ytm

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import okhttp3.OkHttpClient
import okhttp3.RequestBody.Companion.toRequestBody
import org.schabi.newpipe.extractor.NewPipe
import org.schabi.newpipe.extractor.ServiceList
import org.schabi.newpipe.extractor.downloader.Downloader
import org.schabi.newpipe.extractor.downloader.Request
import org.schabi.newpipe.extractor.downloader.Response
import org.schabi.newpipe.extractor.stream.DeliveryMethod
import org.schabi.newpipe.extractor.stream.StreamInfo
import java.util.concurrent.ConcurrentHashMap

/** Dipanggil dari Rust. Semua akses ke pemutar dipindah ke main thread. */
object Bridge {
    private val main = Handler(Looper.getMainLooper())
    private val info = ConcurrentHashMap<String, MediaMetadata>()
    private var controller: MediaController? = null
    private var pending: ((MediaController) -> Unit)? = null
    @Volatile private var snapshot = "idle|0"
    private var loading = false
    private var retried: String? = null
    private var appContext: Context? = null

    @JvmStatic fun init(context: Context) {
        NewPipe.init(Http)
        val app = context.applicationContext
        appContext = app
        main.post {
            if (controller != null) return@post
            val token = SessionToken(app, ComponentName(app, PlaybackService::class.java))
            val future = MediaController.Builder(app, token).buildAsync()
            future.addListener({
                val c = runCatching { future.get() }.getOrNull() ?: return@addListener
                controller = c
                c.addListener(object : Player.Listener {
                    override fun onPlayerError(error: PlaybackException) {
                        val id = c.currentMediaItem?.mediaId
                        forget() // URL mungkin kedaluwarsa atau ditolak
                        if (id != null && id != retried) {
                            retried = id
                            c.prepare()
                            c.play()
                        } else {
                            snapshot = "error|${error.errorCodeName}|"
                        }
                    }

                    override fun onPlaybackStateChanged(state: Int) {
                        if (state == Player.STATE_READY) {
                            retried = null
                            prefetch(c)
                        }
                    }

                    override fun onMediaItemTransition(item: MediaItem?, reason: Int) = prefetch(c)
                })
                pending?.invoke(c)
                pending = null
                tick()
            }, app.mainExecutor)
        }
    }

    /** Memuat URL lagu berikutnya di latar belakang agar pergantian lagu cepat. */
    private fun prefetch(c: MediaController) {
        val next = c.nextMediaItemIndex
        if (next == androidx.media3.common.C.INDEX_UNSET) return
        val item = c.getMediaItemAt(next)
        if (item.requestMetadata.mediaUri?.scheme != "ytm") return
        // Gagal di sini tidak apa-apa: URL dimuat lagi saat lagunya diputar.
        Thread { runCatching { streamUrl(item.mediaId) } }.start()
    }

    private fun tick() {
        val c = controller ?: return
        if (!loading && c.playerError == null) {
            val state = when {
                c.playbackState == Player.STATE_ENDED -> "ended|0"
                c.playbackState == Player.STATE_IDLE -> "idle|0"
                c.playWhenReady -> "playing|${c.currentPosition / 1000}"
                else -> "paused|0"
            }
            snapshot = "$state|${c.currentMediaItem?.mediaId.orEmpty()}"
        }
        main.postDelayed(::tick, 500)
    }

    private fun run(action: (MediaController) -> Unit): String {
        main.post { controller?.let(action) ?: run { pending = action } }
        return ""
    }

    class Resolved(val url: String, val ua: String)

    private val resolved = ConcurrentHashMap<String, Resolved>()
    private val probe = OkHttpClient()
    // Tiap klien YouTube menolak User-Agent tertentu, jadi beberapa dicoba.
    private val agents = listOf(
        System.getProperty("http.agent") ?: "Mozilla/5.0 (Android 14; Mobile)",
        "Mozilla/5.0 (Windows NT 10.0; rv:128.0) Gecko/20100101 Firefox/128.0",
        "com.google.android.youtube/19.09.37 (Linux; U; Android 14) gzip",
    )

    private fun works(url: String, ua: String) = try {
        val request = okhttp3.Request.Builder().url(url).header("User-Agent", ua).header("Range", "bytes=0-1").build()
        probe.newCall(request).execute().use { it.code in 200..299 }
    } catch (e: Exception) {
        false
    }

    /** Memilih stream yang benar-benar bisa dibuka; yang ditolak (403) dilewati. */
    private fun pick(id: String, high: Boolean): Resolved {
        val info = StreamInfo.getInfo(ServiceList.YouTube, "https://www.youtube.com/watch?v=$id")
        val streams = info.audioStreams
            .filter { it.deliveryMethod == DeliveryMethod.PROGRESSIVE_HTTP && it.isUrl }
            .sortedBy { it.averageBitrate }
            .let { if (high) it.reversed() else it }
        for (stream in streams.take(4)) for (ua in agents) if (works(stream.content, ua)) return Resolved(stream.content, ua)
        throw java.io.IOException("semua stream ditolak server (HTTP 403)")
    }

    /** Untuk unduhan: "url\nuser-agent". */
    @JvmStatic fun resolveq(id: String, high: String): String = try {
        val r = pick(id, high == "true")
        r.url + "\n" + r.ua
    } catch (e: Exception) {
        "ERR:${e.message}"
    }

    @JvmStatic fun resolve(id: String): String = try {
        val s = StreamInfo.getInfo(ServiceList.YouTube, "https://www.youtube.com/watch?v=$id")
        val audio = s.audioStreams
            .filter { it.deliveryMethod == DeliveryMethod.PROGRESSIVE_HTTP && it.isUrl }
            .maxByOrNull { it.averageBitrate }
        if (audio == null) "ERR:tidak ada stream audio" else {
            info[audio.content] = MediaMetadata.Builder().setTitle(s.name).setArtist(s.uploaderName)
                .setArtworkUri(Uri.parse("https://i.ytimg.com/vi/$id/hqdefault.jpg")).build()
            audio.content
        }
    } catch (e: Exception) {
        "ERR:${e.message}"
    }

    @JvmStatic fun load(url: String): String {
        snapshot = "loading|0"
        main.post { loading = true }
        return run { c ->
            val item = MediaItem.Builder()
                .setMediaMetadata(info[url] ?: MediaMetadata.EMPTY)
                .setRequestMetadata(MediaItem.RequestMetadata.Builder().setMediaUri(Uri.parse(url)).build())
                .build()
            c.setMediaItem(item)
            c.prepare()
            c.play()
            loading = false
        }
    }

    /** Dipanggil service di thread pemuat, tepat sebelum lagu dibaca. */
    fun streamUrl(id: String): Resolved = resolved[id] ?: pick(id, true).also { resolved[id] = it }

    fun forget() = resolved.clear()

    private fun parse(spec: String) = spec.lines().map { line ->
        val (id, title, artist, path) = line.split('\t')
        val meta = MediaMetadata.Builder().setTitle(title).setArtist(artist)
            .setArtworkUri(Uri.parse("https://i.ytimg.com/vi/$id/hqdefault.jpg")).build()
        val uri = if (path.isEmpty()) Uri.parse("ytm://$id") else Uri.fromFile(java.io.File(path))
        MediaItem.Builder().setMediaId(id).setMediaMetadata(meta)
            .setRequestMetadata(MediaItem.RequestMetadata.Builder().setMediaUri(uri).build()).build()
    }

    private fun repeatOf(mode: String) = when (mode) {
        "one" -> Player.REPEAT_MODE_ONE
        "all" -> Player.REPEAT_MODE_ALL
        else -> Player.REPEAT_MODE_OFF
    }

    @JvmStatic fun queue(spec: String, start: String, repeat: String): String {
        snapshot = "loading|0|"
        main.post { loading = true }
        val items = parse(spec)
        return run { c ->
            c.setMediaItems(items, start.toIntOrNull() ?: 0, 0L)
            c.repeatMode = repeatOf(repeat)
            c.prepare()
            c.play()
            loading = false
        }
    }

    /** Mengganti isi antrean di sekitar lagu aktif tanpa menghentikannya. */
    @JvmStatic fun requeue(spec: String, at: String, repeat: String): String {
        val items = parse(spec)
        val index = at.toIntOrNull() ?: 0
        return run { c ->
            c.repeatMode = repeatOf(repeat)
            // Abaikan bila lagu aktif sudah berbeda dari yang dikira UI.
            if (c.currentMediaItem?.mediaId != items.getOrNull(index)?.mediaId) return@run
            val current = c.currentMediaItemIndex
            if (current + 1 < c.mediaItemCount) c.removeMediaItems(current + 1, c.mediaItemCount)
            c.addMediaItems(items.drop(index + 1))
            if (current > 0) c.removeMediaItems(0, current)
            c.addMediaItems(0, items.take(index))
        }
    }

    @JvmStatic fun play() = run { it.play() }
    @JvmStatic fun pause() = run { it.pause() }
    @JvmStatic fun seek(secs: String) = run { it.seekTo((secs.toLongOrNull() ?: 0) * 1000) }
    @JvmStatic fun speed(value: String) = run { it.setPlaybackSpeed(value.toFloatOrNull() ?: 1f) }
    @JvmStatic fun equalizer(preset: String): String {
        main.post { PlaybackService.applyEqualizer(preset.toIntOrNull() ?: 0) }
        return ""
    }
    /** Membuka pemasang paket Android untuk APK hasil unduhan. */
    @JvmStatic fun installapk(path: String): String {
        val context = appContext ?: return "ERR:belum siap"
        return try {
            val uri = androidx.core.content.FileProvider.getUriForFile(context, "id.pribadi.ytm.files", java.io.File(path))
            val intent = android.content.Intent(android.content.Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION or android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(intent)
            ""
        } catch (e: Exception) {
            "ERR:${e.message}"
        }
    }

    @JvmStatic fun keepalive(on: String): String {
        val context = appContext ?: return "ERR:belum siap"
        val intent = android.content.Intent(context, DownloadService::class.java)
        return try {
            if (on == "1") context.startForegroundService(intent) else context.stopService(intent)
            ""
        } catch (e: Exception) {
            "ERR:${e.message}" // mis. dilarang mulai dari latar belakang
        }
    }

    /** Perintah ke service: berhenti (jeda) saat lagu yang sedang diputar selesai. */
    @JvmStatic fun stopafter(on: String): String = run { c ->
        val args = android.os.Bundle().apply { putBoolean("on", on == "1") }
        c.sendCustomCommand(androidx.media3.session.SessionCommand("stop_after", android.os.Bundle.EMPTY), args)
    }
    @JvmStatic fun poll() = snapshot
}

private object Http : Downloader() {
    private val client = OkHttpClient()

    override fun execute(request: Request): Response {
        val builder = okhttp3.Request.Builder().url(request.url())
            .method(request.httpMethod(), request.dataToSend()?.toRequestBody())
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; rv:128.0) Gecko/20100101 Firefox/128.0")
        request.headers().forEach { (name, values) ->
            builder.removeHeader(name)
            values.forEach { builder.addHeader(name, it) }
        }
        client.newCall(builder.build()).execute().use {
            return Response(it.code, it.message, it.headers.toMultimap(), it.body?.string(), it.request.url.toString())
        }
    }
}
