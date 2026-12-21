package app.holm

import android.app.Application
import app.holm.core.AndroidEncryptedSecretStore
import app.holm.core.HolmAndroidEngine
import app.holm.core.SecureKeyStore
import app.holm.network.LlmHttpClient
import app.holm.reminders.ReminderScheduler
import app.holm.shaper.ShaperController
import app.holm.sync.SyncCoordinator
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

class HolmApplication : Application() {
    val applicationScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    lateinit var keyStore: SecureKeyStore
        private set
    lateinit var engine: HolmAndroidEngine
        private set
    lateinit var llmClient: LlmHttpClient
        private set
    lateinit var shaperController: ShaperController
        private set
    lateinit var syncCoordinator: SyncCoordinator
        private set

    override fun onCreate() {
        super.onCreate()
        keyStore = SecureKeyStore(AndroidEncryptedSecretStore(this))
        engine = HolmAndroidEngine.open(this, keyStore)
        llmClient = LlmHttpClient()
        shaperController = ShaperController(engine, llmClient, applicationScope)
        syncCoordinator = SyncCoordinator(engine)
        ReminderScheduler.ensureNotificationChannel(this)
    }
}
