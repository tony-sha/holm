package app.holm.agent

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import androidx.core.content.ContextCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.Locale

enum class VoiceInputAvailability {
    READY,
    PERMISSION_NEEDED,
    UNAVAILABLE,
}

sealed interface VoiceInputState {
    data object Idle : VoiceInputState
    data class Listening(val partialText: String = "") : VoiceInputState
    data class Result(val text: String) : VoiceInputState
    data object QuietFallbackToKeyboard : VoiceInputState
}

/**
 * Pure JVM-testable helper determining whether on-device voice can run or must quietly
 * fall back to keyboard input (Design v3 §4.4 / TC-V050-AG-23).
 */
object OnDeviceVoiceAvailability {
    fun resolve(hasRecordAudioPermission: Boolean, isRecognitionServiceAvailable: Boolean): VoiceInputAvailability =
        when {
            !isRecognitionServiceAvailable -> VoiceInputAvailability.UNAVAILABLE
            !hasRecordAudioPermission -> VoiceInputAvailability.PERMISSION_NEEDED
            else -> VoiceInputAvailability.READY
        }

    fun buildOfflineRecognizerIntent(languageTag: String): Intent =
        Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_LANGUAGE, languageTag)
            putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
            putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1)
        }
}

/**
 * On-device Android speech recognizer (`EXTRA_PREFER_OFFLINE = true`).
 * Zero audio upload; quietly falls back to keyboard when permission is denied or no service exists.
 */
class OnDeviceVoiceInput(
    private val context: Context,
) {
    private val _state = MutableStateFlow<VoiceInputState>(VoiceInputState.Idle)
    val state: StateFlow<VoiceInputState> = _state.asStateFlow()

    private var recognizer: SpeechRecognizer? = null

    fun checkAvailability(): VoiceInputAvailability {
        val hasPerm = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.RECORD_AUDIO,
        ) == PackageManager.PERMISSION_GRANTED
        val serviceOk = runCatching { SpeechRecognizer.isRecognitionAvailable(context) }.getOrDefault(false)
        return OnDeviceVoiceAvailability.resolve(hasPerm, serviceOk)
    }

    fun startListening(locale: Locale = Locale.getDefault()) {
        if (checkAvailability() != VoiceInputAvailability.READY) {
            _state.value = VoiceInputState.QuietFallbackToKeyboard
            return
        }
        stopListening()
        val instance = runCatching {
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S &&
                SpeechRecognizer.isOnDeviceRecognitionAvailable(context)
            ) {
                SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
            } else {
                SpeechRecognizer.createSpeechRecognizer(context)
            }
        }.getOrNull()
        if (instance == null) {
            _state.value = VoiceInputState.QuietFallbackToKeyboard
            return
        }
        recognizer = instance
        instance.setRecognitionListener(
            object : RecognitionListener {
                override fun onReadyForSpeech(params: Bundle?) {
                    _state.value = VoiceInputState.Listening("")
                }

                override fun onBeginningOfSpeech() = Unit
                override fun onRmsChanged(rmsdB: Float) = Unit
                override fun onBufferReceived(buffer: ByteArray?) = Unit
                override fun onEndOfSpeech() = Unit

                override fun onError(error: Int) {
                    destroyRecognizer()
                    _state.value = VoiceInputState.QuietFallbackToKeyboard
                }

                override fun onResults(results: Bundle?) {
                    val best = results
                        ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                        ?.firstOrNull()
                        ?.trim()
                        .orEmpty()
                    destroyRecognizer()
                    _state.value = if (best.isNotEmpty()) {
                        VoiceInputState.Result(best)
                    } else {
                        VoiceInputState.Idle
                    }
                }

                override fun onPartialResults(partialResults: Bundle?) {
                    val partial = partialResults
                        ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                        ?.firstOrNull()
                        ?.trim()
                        .orEmpty()
                    if (partial.isNotEmpty()) {
                        _state.value = VoiceInputState.Listening(partial)
                    }
                }

                override fun onEvent(eventType: Int, params: Bundle?) = Unit
            },
        )
        runCatching {
            instance.startListening(OnDeviceVoiceAvailability.buildOfflineRecognizerIntent(locale.toLanguageTag()))
            _state.value = VoiceInputState.Listening("")
        }.onFailure {
            destroyRecognizer()
            _state.value = VoiceInputState.QuietFallbackToKeyboard
        }
    }

    fun stopListening() {
        runCatching { recognizer?.stopListening() }
        destroyRecognizer()
        if (_state.value is VoiceInputState.Listening) {
            _state.value = VoiceInputState.Idle
        }
    }

    fun reset() {
        _state.value = VoiceInputState.Idle
    }

    fun onPermissionDenied() {
        destroyRecognizer()
        _state.value = VoiceInputState.QuietFallbackToKeyboard
    }

    fun dispose() {
        destroyRecognizer()
        _state.value = VoiceInputState.Idle
    }

    private fun destroyRecognizer() {
        runCatching { recognizer?.destroy() }
        recognizer = null
    }
}
