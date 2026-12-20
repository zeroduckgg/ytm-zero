package id.pribadi.ytm

import android.media.AudioManager
import android.media.audiofx.Equalizer
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import android.os.Bundle
import androidx.media3.common.Player
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.Futures

/** Foreground service, notifikasi, dan lock screen diurus Media3. */
class PlaybackService : MediaSessionService() {
    private var session: MediaSession? = null

    companion object {
        private var equalizer: Equalizer? = null
        private var preset = 0
        // Gain dB untuk bass, mid, treble; sama dengan versi desktop.
        private val gains = arrayOf(
            intArrayOf(0, 0, 0), intArrayOf(6, 0, 0), intArrayOf(-2, 4, 1), intArrayOf(0, 0, 5),
        )

        fun applyEqualizer(value: Int) {
            preset = value.coerceIn(0, 3)
            val eq = equalizer ?: return
            val (low, high) = eq.bandLevelRange
            for (band in 0 until eq.numberOfBands) {
                val hz = eq.getCenterFreq(band.toShort()) / 1000
                val db = gains[preset][if (hz < 250) 0 else if (hz < 4000) 1 else 2]
                eq.setBandLevel(band.toShort(), (db * 100).coerceIn(low.toInt(), high.toInt()).toShort())
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        val audio = AudioAttributes.Builder().setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build()
        // "ytm://id" diubah jadi URL asli saat dibutuhkan, juga ketika layar mati.
        val source = ResolvingDataSource.Factory(DefaultDataSource.Factory(this)) { spec ->
            if (spec.uri.scheme != "ytm") spec
            else {
                val r = Bridge.streamUrl(spec.uri.host.orEmpty())
                spec.withUri(android.net.Uri.parse(r.url)).withAdditionalHeaders(mapOf("User-Agent" to r.ua))
            }
        }
        val player = ExoPlayer.Builder(this)
            .setMediaSourceFactory(DefaultMediaSourceFactory(this).setDataSourceFactory(source))
            .setAudioAttributes(audio, true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        player.audioSessionId = (getSystemService(AUDIO_SERVICE) as AudioManager).generateAudioSessionId()
        // Sebagian HP tidak menyediakan efek ini.
        equalizer = runCatching { Equalizer(0, player.audioSessionId).apply { enabled = true } }.getOrNull()
        applyEqualizer(preset)
        // "Berhenti setelah lagu ini" berlaku sekali: setelah jeda di akhir lagu, dimatikan lagi.
        player.addListener(object : Player.Listener {
            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                if (reason == Player.PLAY_WHEN_READY_CHANGE_REASON_END_OF_MEDIA_ITEM) player.pauseAtEndOfMediaItems = false
            }
        })
        val callback = object : MediaSession.Callback {
            override fun onConnect(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
            ): MediaSession.ConnectionResult {
                val commands = MediaSession.ConnectionResult.DEFAULT_SESSION_COMMANDS.buildUpon()
                    .add(SessionCommand("stop_after", Bundle.EMPTY)).build()
                return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                    .setAvailableSessionCommands(commands).build()
            }

            override fun onCustomCommand(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
                customCommand: SessionCommand,
                args: Bundle,
            ): ListenableFuture<SessionResult> {
                if (customCommand.customAction == "stop_after") {
                    player.pauseAtEndOfMediaItems = args.getBoolean("on")
                }
                return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
            }

            // URI dari controller harus dipasang ulang di sisi service.
            override fun onAddMediaItems(
                mediaSession: MediaSession,
                controller: MediaSession.ControllerInfo,
                mediaItems: MutableList<MediaItem>,
            ) = Futures.immediateFuture(
                mediaItems.map { it.buildUpon().setUri(it.requestMetadata.mediaUri).build() }.toMutableList()
            )
        }
        session = MediaSession.Builder(this, player).setCallback(callback).build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    override fun onDestroy() {
        session?.run {
            player.release()
            release()
        }
        session = null
        equalizer?.release()
        equalizer = null
        super.onDestroy()
    }
}
