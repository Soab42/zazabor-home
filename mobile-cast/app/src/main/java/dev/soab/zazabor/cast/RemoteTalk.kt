package dev.soab.zazabor.cast

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaFormat
import android.media.MediaRecorder
import kotlin.concurrent.thread

/**
 * Push to talk: while Remote's Talk button is held, the phone's microphone goes to the PC's
 * speakers. The voice source has the phone's echo cancelling and noise suppression; MediaCodec
 * encodes it as Opus (48 kHz mono, 20 ms packets, 32 kbps), and each bare packet goes to
 * [onPacket] (on the recording thread). [onError] says why it stopped early.
 */
class RemoteTalk(private val onPacket: (ptsUs: Long, packet: ByteArray) -> Unit, private val onError: (String) -> Unit) {
    companion object {
        const val RATE = 48_000
        private const val BITRATE = 32_000
        /** 20 ms of 16-bit mono samples. */
        private const val CHUNK = RATE / 50 * 2
    }

    @Volatile private var running = true

    /** The caller has checked that the microphone is allowed. */
    @SuppressLint("MissingPermission")
    fun start(): RemoteTalk {
        thread(name = "zrem-talk", isDaemon = true) {
            var rec: AudioRecord? = null
            var codec: MediaCodec? = null
            try {
                val min = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
                rec = AudioRecord(MediaRecorder.AudioSource.VOICE_COMMUNICATION, RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, maxOf(min, CHUNK * 10))
                if (rec.state != AudioRecord.STATE_INITIALIZED) throw IllegalStateException("The microphone didn't open")
                val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, RATE, 1).apply {
                    setInteger(MediaFormat.KEY_BIT_RATE, BITRATE)
                }
                codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS)
                codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                codec.start()
                rec.startRecording()
                val pcm = ByteArray(CHUNK)
                val info = MediaCodec.BufferInfo()
                var samples = 0L
                while (running) {
                    val n = rec.read(pcm, 0, pcm.size)
                    if (n <= 0) continue
                    val input = codec.dequeueInputBuffer(10_000)
                    if (input >= 0) {
                        codec.getInputBuffer(input)?.apply {
                            clear()
                            put(pcm, 0, minOf(n, remaining()))
                        }
                        codec.queueInputBuffer(input, 0, n, samples * 1_000_000 / RATE, 0)
                        samples += n / 2
                    }
                    while (true) {
                        val out = codec.dequeueOutputBuffer(info, 0)
                        if (out < 0) break
                        // The first buffer is the encoder's OpusHead: the PC needs only the packets.
                        if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0 && info.size > 0) {
                            val buffer = codec.getOutputBuffer(out)
                            if (buffer != null) {
                                val packet = ByteArray(info.size)
                                buffer.position(info.offset)
                                buffer.get(packet)
                                onPacket(info.presentationTimeUs, packet)
                            }
                        }
                        codec.releaseOutputBuffer(out, false)
                    }
                }
            } catch (e: Exception) {
                android.util.Log.w("ZazaborRemote", "push to talk stopped", e)
                if (running) onError(e.message ?: "The microphone stopped")
            } finally {
                try {
                    rec?.stop()
                } catch (_: Exception) {
                }
                rec?.release()
                try {
                    codec?.stop()
                } catch (_: Exception) {
                }
                codec?.release()
            }
        }
        return this
    }

    fun stop() {
        running = false
    }
}
