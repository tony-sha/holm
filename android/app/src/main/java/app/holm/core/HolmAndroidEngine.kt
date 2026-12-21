package app.holm.core

import android.content.Context
import uniffi.holm_ffi.FfiActionOutcome
import uniffi.holm_ffi.FfiActionRequest
import uniffi.holm_ffi.FfiConfirmSpec
import uniffi.holm_ffi.FfiDownloadedBlobRecord
import uniffi.holm_ffi.FfiEncryptedDeltaBlob
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiHtmlExportMode
import uniffi.holm_ffi.FfiHtmlExportResult
import uniffi.holm_ffi.FfiImportPreview
import uniffi.holm_ffi.FfiIslandSnapshot
import uniffi.holm_ffi.FfiIslandSummary
import uniffi.holm_ffi.FfiRemoteSyncBlob
import uniffi.holm_ffi.FfiRevisionBranchInfo
import uniffi.holm_ffi.FfiRevisionInfo
import uniffi.holm_ffi.FfiShapeMode
import uniffi.holm_ffi.FfiShapeRequest
import uniffi.holm_ffi.FfiShapeStep
import uniffi.holm_ffi.FfiSyncApplyReport
import uniffi.holm_ffi.FfiSyncKeyBundle
import uniffi.holm_ffi.HolmEngine
import uniffi.holm_ffi.syncDescribeMasterKey
import uniffi.holm_ffi.syncGenerateIdentity
import uniffi.holm_ffi.syncImportKeyMaterial
import java.io.File
import java.util.TimeZone

/**
 * Thread-safe Android repository wrapping the zero-network UniFFI `HolmEngine`.
 * SQLite lives strictly inside private app storage (`filesDir/holm.sqlite`).
 * Secrets (API key, sync master key, WebDAV password) live in `SecureKeyStore` (Android Keystore).
 */
class HolmAndroidEngine private constructor(
    private val engine: HolmEngine,
    val keyStore: SecureKeyStore,
    val dbFilePath: String,
    val deviceId: String,
) {
    private fun currentTzOffsetSecs(): Int = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000

    fun installSeedIfEmpty(seedJson: String): String = engine.installSeedIfEmpty(seedJson)

    fun restoreSeeds(seedJsons: List<String>): List<String> {
        return seedJsons.map { json -> engine.installSeedIfEmpty(json) }
    }

    fun listIslands(): List<FfiIslandSummary> = engine.listIslands()

    fun loadIslandSnapshot(
        islandId: String,
        viewId: String = "home",
        viewState: Map<String, FfiHolmValue> = emptyMap(),
        routeParams: Map<String, FfiHolmValue> = emptyMap(),
        snapshotSeq: ULong = 1uL,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiIslandSnapshot = engine.loadIslandSnapshot(
        islandId = islandId,
        viewId = viewId,
        viewState = viewState,
        routeParams = routeParams,
        snapshotSeq = snapshotSeq,
        nowMs = nowMs,
        tzOffsetSecs = tzOffsetSecs,
    )

    fun executeAction(
        islandId: String,
        actionId: String,
        activeViewId: String,
        args: Map<String, FfiHolmValue> = emptyMap(),
        formDraft: Map<String, FfiHolmValue> = emptyMap(),
        viewState: Map<String, FfiHolmValue> = emptyMap(),
        routeParams: Map<String, FfiHolmValue> = emptyMap(),
        snapshotSeq: ULong = 1uL,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiActionOutcome = engine.executeAction(
        FfiActionRequest(
            islandId = islandId,
            actionId = actionId,
            activeViewId = activeViewId,
            args = args,
            formDraft = formDraft,
            viewState = viewState,
            routeParams = routeParams,
            snapshotSeq = snapshotSeq,
            nowMs = nowMs,
            tzOffsetSecs = tzOffsetSecs,
        ),
    )

    fun getActionConfirm(islandId: String, actionId: String): FfiConfirmSpec? =
        engine.getActionConfirm(islandId, actionId)

    fun deleteRecord(
        islandId: String,
        entityId: String,
        recordId: String,
        nowMs: Long = System.currentTimeMillis(),
    ) {
        engine.deleteRecord(islandId, entityId, recordId, nowMs)
    }

    fun deleteIsland(islandId: String, nowMs: Long = System.currentTimeMillis()) {
        engine.deleteIsland(islandId, nowMs)
        keyStore.saveIslandThemeJson(islandId, null)
    }

    fun listRevisions(islandId: String): List<FfiRevisionInfo> = engine.listRevisions(islandId)

    fun rollbackToRevision(
        islandId: String,
        targetRevId: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiRevisionInfo = engine.rollbackToRevision(islandId, targetRevId, nowMs, tzOffsetSecs)

    // --- Offline HTML & .holm.json ---

    fun exportIslandHtml(
        islandId: String,
        mode: FfiHtmlExportMode,
        locale: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiHtmlExportResult = engine.exportIslandHtml(islandId, mode, locale, nowMs, tzOffsetSecs)

    fun exportIslandPackageJson(islandId: String): String = engine.exportIslandPackageJson(islandId)

    fun previewImportIslandFile(
        fileContent: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiImportPreview = engine.previewImportIslandFile(fileContent, nowMs, tzOffsetSecs)

    fun commitImportIslandFile(
        fileContent: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiIslandSummary = engine.commitImportIslandFile(fileContent, nowMs, tzOffsetSecs)

    // --- Shaper inversion-of-control loop ---

    fun beginShape(
        mode: FfiShapeMode,
        instruction: String,
        injectMemories: Boolean = true,
    ): FfiShapeStep = engine.beginShape(
        FfiShapeRequest(
            mode = mode,
            instruction = instruction,
            injectMemories = injectMemories,
        ),
    )

    fun stepShape(
        sessionId: String,
        rawLlmOutput: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiShapeStep = engine.stepShape(sessionId, rawLlmOutput, nowMs, tzOffsetSecs)

    fun refineShape(
        sessionId: String,
        followUpInstruction: String,
        selectedIrNodeId: String? = null,
    ): FfiShapeStep = engine.refineShape(sessionId, followUpInstruction, selectedIrNodeId)

    fun cancelRefine(sessionId: String) = engine.cancelRefine(sessionId)

    fun commitShape(sessionId: String, nowMs: Long = System.currentTimeMillis()): FfiRevisionInfo =
        engine.commitShape(sessionId, nowMs)

    fun discardShape(sessionId: String) = engine.discardShape(sessionId)

    // --- E2EE Sync (batch_version = 1 & 2) ---

    fun generateSyncIdentity(): FfiSyncKeyBundle {
        val bundle = syncGenerateIdentity()
        keyStore.saveSyncMasterKey(bundle.masterKey)
        return bundle
    }

    fun importSyncKeyMaterial(input: String): FfiSyncKeyBundle {
        val bundle = syncImportKeyMaterial(input)
        keyStore.saveSyncMasterKey(bundle.masterKey)
        return bundle
    }

    fun describeStoredSyncKey(): FfiSyncKeyBundle? {
        val bytes = keyStore.getSyncMasterKey() ?: return null
        return runCatching { syncDescribeMasterKey(bytes) }.getOrNull()
    }

    fun syncPreparePush(
        masterKey: ByteArray,
        includeGlobalPrefsV2: Boolean,
    ): List<FfiEncryptedDeltaBlob> {
        return if (includeGlobalPrefsV2) {
            engine.syncPreparePushWithOptions(deviceId, masterKey, true)
        } else {
            engine.syncPreparePush(deviceId, masterKey)
        }
    }

    fun syncMarkPushed(opIds: List<String>, nowMs: Long = System.currentTimeMillis()): ULong =
        engine.syncMarkPushed(opIds, nowMs)

    fun syncIngestRemoteBlobs(
        blobs: List<FfiRemoteSyncBlob>,
        masterKey: ByteArray,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiSyncApplyReport = engine.syncIngestRemoteBlobs(blobs, masterKey, nowMs, tzOffsetSecs)

    fun syncRescanQuarantinedV2Once(): List<String> = engine.syncRescanQuarantinedV2Once()

    fun syncListDownloadedBlobs(): List<String> = engine.syncListDownloadedBlobs()

    fun syncMarkBlobsDownloaded(
        blobs: List<FfiDownloadedBlobRecord>,
        nowMs: Long = System.currentTimeMillis(),
    ) {
        engine.syncMarkBlobsDownloaded(blobs, nowMs)
    }

    fun syncPendingPushCount(): ULong = engine.syncPendingPushCount()

    fun syncListRevisionBranches(islandId: String): List<FfiRevisionBranchInfo> =
        engine.syncListRevisionBranches(islandId)

    fun syncResolveRevisionBranch(branchRevId: String) {
        engine.syncResolveRevisionBranch(branchRevId)
    }

    fun close() {
        engine.close()
    }

    companion object {
        const val DB_FILE_NAME = "holm.sqlite"

        fun open(context: Context, keyStore: SecureKeyStore): HolmAndroidEngine {
            val deviceId = keyStore.getOrCreateDeviceId()
            val dbFile = File(context.applicationContext.filesDir, DB_FILE_NAME)
            val engine = HolmEngine.openWithDeviceId(dbFile.absolutePath, deviceId)
            return HolmAndroidEngine(engine, keyStore, dbFile.absolutePath, deviceId)
        }

        fun openInMemory(keyStore: SecureKeyStore = SecureKeyStore(InMemorySecretStore())): HolmAndroidEngine {
            val deviceId = keyStore.getOrCreateDeviceId()
            val engine = HolmEngine.openInMemory()
            return HolmAndroidEngine(engine, keyStore, ":memory:", deviceId)
        }
    }
}
