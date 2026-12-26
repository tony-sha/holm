package app.holm.core

import android.content.Context
import uniffi.holm_ffi.FfiActionOutcome
import uniffi.holm_ffi.FfiActionRequest
import uniffi.holm_ffi.FfiBlueprintImportPreview
import uniffi.holm_ffi.FfiConfirmSpec
import uniffi.holm_ffi.FfiCrossIslandCapability
import uniffi.holm_ffi.FfiCrossIslandGrant
import uniffi.holm_ffi.FfiDownloadedBlobRecord
import uniffi.holm_ffi.FfiEncodedBlueprint
import uniffi.holm_ffi.FfiEncryptedDeltaBlob
import uniffi.holm_ffi.FfiGalleryTemplateInfo
import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiHtmlExportMode
import uniffi.holm_ffi.FfiHtmlExportResult
import uniffi.holm_ffi.FfiImportPreview
import uniffi.holm_ffi.FfiIslandReminderPrefs
import uniffi.holm_ffi.FfiIslandSchemaBrief
import uniffi.holm_ffi.FfiIslandSnapshot
import uniffi.holm_ffi.FfiIslandSummary
import uniffi.holm_ffi.FfiRemoteSyncBlob
import uniffi.holm_ffi.FfiReminderFireLogEntry
import uniffi.holm_ffi.FfiReminderSpecSummary
import androidx.compose.ui.graphics.asImageBitmap
import uniffi.holm_ffi.FfiRevisionBranchInfo
import uniffi.holm_ffi.FfiRevisionInfo
import uniffi.holm_ffi.FfiScheduledReminder
import uniffi.holm_ffi.FfiShapeMode
import uniffi.holm_ffi.FfiShapeRequest
import uniffi.holm_ffi.FfiSessionEntryMode
import uniffi.holm_ffi.FfiSessionEntryRequest
import uniffi.holm_ffi.FfiShapeStep
import uniffi.holm_ffi.FfiSyncApplyReport
import uniffi.holm_ffi.FfiSyncKeyBundle
import uniffi.holm_ffi.FfiThemeSpec
import uniffi.holm_ffi.FfiTriggeredReminder
import uniffi.holm_ffi.HolmEngine
import uniffi.holm_ffi.syncDescribeMasterKey
import uniffi.holm_ffi.syncGenerateIdentity
import uniffi.holm_ffi.syncImportKeyMaterial
import app.holm.quickcapture.QuickCaptureDraft
import app.holm.quickcapture.QuickCaptureEngine
import app.holm.quickcapture.QuickCaptureSource
import app.holm.quickcapture.QuickCaptureTokenMatch
import app.holm.quickcapture.QuickCaptureValidationResult
import app.holm.widget.IslandOrderHelper
import uniffi.holm_ffi.FfiAttachmentGcReport
import uniffi.holm_ffi.FfiDataToIslandCommitResult
import uniffi.holm_ffi.FfiDataToIslandDetailedPreview
import uniffi.holm_ffi.FfiDropDataFormat
import uniffi.holm_ffi.FfiEvolutionFrame
import uniffi.holm_ffi.FfiForkIslandRequest
import uniffi.holm_ffi.FfiForkIslandResult
import uniffi.holm_ffi.FfiLayoutTweakRequest
import uniffi.holm_ffi.FfiLayoutTweakResult
import uniffi.holm_ffi.FfiLocalQaAnswer
import uniffi.holm_ffi.FfiMarkdownConflictPolicy
import uniffi.holm_ffi.FfiMarkdownSyncReport
import uniffi.holm_ffi.FfiMediaAttachmentMeta
import uniffi.holm_ffi.FfiMediaReadResult
import uniffi.holm_ffi.FfiMediaUsageSummary
import uniffi.holm_ffi.FfiOfflineMemoryCandidate
import uniffi.holm_ffi.FfiQuickCaptureSource
import uniffi.holm_ffi.FfiStoredThemePack
import uniffi.holm_ffi.FfiTalkIntentResult
import uniffi.holm_ffi.FfiTalkMode
import uniffi.holm_ffi.FfiThemePackValidationResult
import app.holm.quickcapture.TalkEngine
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
) : TalkEngine {
    private val thumbCache = object : android.util.LruCache<String, androidx.compose.ui.graphics.ImageBitmap>(24 * 1024 * 1024) {
        override fun sizeOf(key: String, value: androidx.compose.ui.graphics.ImageBitmap): Int =
            (value.width * value.height * 4).coerceAtLeast(1)
    }
    private val fullCache = object : android.util.LruCache<String, androidx.compose.ui.graphics.ImageBitmap>(32 * 1024 * 1024) {
        override fun sizeOf(key: String, value: androidx.compose.ui.graphics.ImageBitmap): Int =
            (value.width * value.height * 4).coerceAtLeast(1)
    }

    private fun currentTzOffsetSecs(): Int = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000

    fun storageBaseDir(): String = File(dbFilePath).parent ?: ""

    fun loadThumbnailBitmap(attachmentId: String): androidx.compose.ui.graphics.ImageBitmap? {
        if (attachmentId.length != 64 || !attachmentId.all { it in '0'..'9' || it in 'a'..'f' }) {
            return null
        }
        thumbCache.get(attachmentId)?.let { return it }
        val baseDir = storageBaseDir()
        if (baseDir.isBlank()) return null
        val bytes = runCatching {
            engine.readMediaAttachment(baseDir, attachmentId, true)?.bytes
                ?: engine.readMediaAttachment(baseDir, attachmentId, false)?.bytes
        }.getOrNull() ?: return null
        val bmp = runCatching {
            android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        }.getOrNull()?.asImageBitmap()
            ?: return null
        thumbCache.put(attachmentId, bmp)
        return bmp
    }

    fun loadFullBitmap(attachmentId: String): androidx.compose.ui.graphics.ImageBitmap? {
        if (attachmentId.length != 64 || !attachmentId.all { it in '0'..'9' || it in 'a'..'f' }) {
            return null
        }
        fullCache.get(attachmentId)?.let { return it }
        val baseDir = storageBaseDir()
        if (baseDir.isBlank()) return null
        val bytes = runCatching {
            engine.readMediaAttachment(baseDir, attachmentId, false)?.bytes
                ?: engine.readMediaAttachment(baseDir, attachmentId, true)?.bytes
        }.getOrNull() ?: return null
        val bmp = runCatching {
            android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        }.getOrNull()?.asImageBitmap()
            ?: return null
        fullCache.put(attachmentId, bmp)
        return bmp
    }

    fun installSeedIfEmpty(seedJson: String): String = engine.installSeedIfEmpty(seedJson)

    fun seedMissingStarterIslandsOnce(seedJsons: List<String>): List<String> =
        engine.seedMissingStarterIslandsOnce(seedJsons)

    fun evaluateDueRoutines(
        nowMs: Long,
        tzOffsetSecs: Int,
        locale: String,
    ): List<uniffi.holm_ffi.FfiAgentRoutineRun> =
        engine.evaluateDueRoutines(nowMs, tzOffsetSecs, locale)

    fun restoreSeeds(seedJsons: List<String>): List<String> {
        return seedJsons.map { json -> engine.installSeedIfEmpty(json) }
    }

    fun listIslands(): List<FfiIslandSummary> {
        return engine.listIslands()
    }

    /**
     * Persists a custom island order in SQLite (`islands.sort_order`).
     */
    fun reorderIslands(orderedIslandIds: List<String>) {
        engine.reorderIslands(orderedIslandIds)
    }

    /**
     * Atomically persists a full-set record order into [sortField] (`1.0, 2.0, ..., N.0`)
     * for a sortable entity list (Item 99 A3 / A10 / A12).
     */
    fun reorderRecords(
        islandId: String,
        entity: String,
        sortField: String,
        orderedRecordIds: List<String>,
        nowMs: Long = System.currentTimeMillis(),
    ): FfiActionOutcome = engine.reorderRecords(islandId, entity, sortField, orderedRecordIds, nowMs)

    // --- v0.4.0 Quick Capture (WS-E) ---

    override fun parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): QuickCaptureDraft {
        val res = engine.parseQuickCapture(islandId, entity, inputText, nowMs, tzOffsetSecs)
        return QuickCaptureDraft(
            entity = res.entity,
            rawInput = res.rawInput,
            fields = res.fields,
            fieldLabels = res.fieldLabels,
            fieldLabelsEn = res.fieldLabelsEn,
            matchedTokens = res.matchedTokens.map {
                QuickCaptureTokenMatch(
                    field = it.field,
                    matchedText = it.matchedText,
                    unitHint = it.unitHint,
                    confidence = it.confidence,
                )
            },
            confidence = res.confidence,
            missingRequired = res.missingRequired,
            warnings = res.warnings,
            source = if (res.source == FfiQuickCaptureSource.ON_DEVICE_AI) {
                QuickCaptureSource.ON_DEVICE_AI
            } else {
                QuickCaptureSource.DETERMINISTIC
            },
            latencyUs = res.latencyUs.toLong(),
        )
    }

    override fun validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: Map<String, FfiHolmValue>,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): QuickCaptureValidationResult {
        val res = engine.validateQuickCaptureDraft(islandId, entity, draftFields, nowMs, tzOffsetSecs)
        return QuickCaptureValidationResult(
            entity = res.entity,
            valid = res.valid,
            sanitizedFields = res.sanitizedFields,
            fieldErrors = res.fieldErrors,
            missingRequired = res.missingRequired,
            defaultedFields = res.defaultedFields,
        )
    }

    fun extractOfflineMemoryCandidates(
        islandId: String,
        limit: UInt = 5u,
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): List<FfiOfflineMemoryCandidate> =
        engine.extractOfflineMemoryCandidates(islandId, limit, tzOffsetSecs)

    fun extractAllOfflineMemoryCandidates(
        limit: UInt = 6u,
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): List<FfiOfflineMemoryCandidate> =
        engine.extractAllOfflineMemoryCandidates(limit, tzOffsetSecs)

    fun extractMemoryCandidatesFromPrompt(prompt: String): List<FfiOfflineMemoryCandidate> =
        engine.extractMemoryCandidatesFromPrompt(prompt)

    fun autoMemoryKeySlug(
        category: uniffi.holm_ffi.FfiOfflineMemoryCategory,
        content: String,
    ): String = engine.autoMemoryKeySlug(category, content)

    fun listShaperMemories(includeDisabled: Boolean = true): List<uniffi.holm_ffi.FfiShaperMemory> =
        engine.listShaperMemories(includeDisabled)

    fun upsertShaperMemory(
        memoryId: String? = null,
        category: uniffi.holm_ffi.FfiMemoryCategory,
        keySlug: String,
        content: String,
        enabled: Boolean = true,
        nowMs: Long = System.currentTimeMillis(),
    ): uniffi.holm_ffi.FfiShaperMemory =
        engine.upsertShaperMemory(memoryId, category, keySlug, content, enabled, nowMs)

    fun deleteShaperMemory(memoryId: String, nowMs: Long = System.currentTimeMillis()) {
        engine.deleteShaperMemory(memoryId, nowMs)
    }

    // --- v0.4.0 Local Media Attachments (WS-D) ---

    fun saveMediaAttachment(
        attachmentsRoot: String,
        mainBytes: ByteArray,
        thumbBytes: ByteArray,
        width: UInt,
        height: UInt,
        nowMs: Long = System.currentTimeMillis(),
    ): FfiMediaAttachmentMeta =
        engine.saveMediaAttachment(attachmentsRoot, mainBytes, thumbBytes, width, height, nowMs)

    fun readMediaAttachment(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Boolean,
    ): FfiMediaReadResult? =
        engine.readMediaAttachment(attachmentsRoot, attachmentId, thumb)

    fun getMediaAttachmentPath(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Boolean,
    ): String? =
        engine.getMediaAttachmentPath(attachmentsRoot, attachmentId, thumb)

    fun bindMediaAttachment(
        islandId: String,
        entity: String,
        recordId: String,
        fieldName: String,
        attachmentId: String,
        nowMs: Long = System.currentTimeMillis(),
    ) {
        engine.bindMediaAttachment(islandId, entity, recordId, fieldName, attachmentId, nowMs)
    }

    /**
     * Saves a resized [app.holm.agent.AgentPendingImage] into local content-addressed storage
     * (`storageBaseDir()`) and returns its 64-hex `attachment_id`, or `null` when storage is `:memory:`.
     */
    fun savePendingAttachment(
        image: app.holm.agent.AgentPendingImage,
        nowMs: Long = System.currentTimeMillis(),
    ): String? {
        image.attachmentId?.takeIf { it.length == 64 }?.let { return it }
        val root = storageBaseDir()
        if (root.isBlank()) return null
        return runCatching {
            saveMediaAttachment(
                attachmentsRoot = root,
                mainBytes = image.mainJpegBytes,
                thumbBytes = image.thumbJpegBytes,
                width = image.width.toUInt(),
                height = image.height.toUInt(),
                nowMs = nowMs,
            ).attachmentId
        }.getOrNull()
    }

    fun gcExpiredAttachments(
        attachmentsRoot: String,
        nowMs: Long = System.currentTimeMillis(),
        graceMs: Long,
    ): FfiAttachmentGcReport =
        engine.gcExpiredAttachments(attachmentsRoot, nowMs, graceMs)

    fun getMediaUsage(islandId: String? = null): FfiMediaUsageSummary =
        engine.getMediaUsage(islandId)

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

    // --- v0.3.0 Theme Engine (WS-D) ---

    fun getIslandTheme(islandId: String): FfiThemeSpec = engine.getIslandTheme(islandId)

    fun setIslandTheme(
        islandId: String,
        theme: FfiThemeSpec,
        nowMs: Long = System.currentTimeMillis(),
    ): FfiRevisionInfo = engine.setIslandTheme(islandId, theme, nowMs)

    // --- v0.3.0 Archipelago (WS-B) ---

    fun listCrossIslandGrants(sourceIslandId: String? = null): List<FfiCrossIslandGrant> =
        engine.listCrossIslandGrants(sourceIslandId)

    fun setCrossIslandGrant(
        sourceIslandId: String,
        targetIslandId: String,
        capability: FfiCrossIslandCapability,
        enabled: Boolean,
        note: String? = null,
    ) {
        engine.setCrossIslandGrant(sourceIslandId, targetIslandId, capability, enabled, note)
    }

    fun listIslandSchemaSummary(islandId: String): FfiIslandSchemaBrief =
        engine.listIslandSchemaSummary(islandId)

    // --- v0.3.0 Reminders (WS-C) ---

    fun computeReminderSchedule(
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
        horizonDays: UInt = 7u,
    ): List<FfiScheduledReminder> = engine.computeReminderSchedule(nowMs, tzOffsetSecs, horizonDays)

    fun evaluateThresholdReminders(
        islandId: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): List<FfiTriggeredReminder> = engine.evaluateThresholdReminders(islandId, nowMs, tzOffsetSecs)

    fun getReminderPrefs(scopeId: String = "__global__"): FfiIslandReminderPrefs =
        engine.getReminderPrefs(scopeId)

    fun setReminderPrefs(
        scopeId: String = "__global__",
        enabled: Boolean,
        quietStartMin: Int?,
        quietEndMin: Int?,
        nowMs: Long = System.currentTimeMillis(),
    ) {
        engine.setReminderPrefs(scopeId, enabled, quietStartMin, quietEndMin, nowMs)
    }

    fun listIslandReminders(islandId: String): List<FfiReminderSpecSummary> =
        engine.listIslandReminders(islandId)

    fun listReminderFireLog(islandId: String, limit: UInt = 20u): List<FfiReminderFireLogEntry> =
        engine.listReminderFireLog(islandId, limit)

    fun recordReminderFired(
        dedupKey: String,
        islandId: String,
        reminderId: String,
        firedAtMs: Long = System.currentTimeMillis(),
        windowBucket: String,
    ): Boolean = engine.recordReminderFired(dedupKey, islandId, reminderId, firedAtMs, windowBucket)

    // --- v0.3.0 Blueprints (WS-E) ---

    fun listGalleryTemplates(): List<FfiGalleryTemplateInfo> = engine.listGalleryTemplates()

    fun encodeIslandBlueprint(
        islandId: String,
        gallerySlug: String? = null,
        stripCrossIslandWrites: Boolean = true,
    ): FfiEncodedBlueprint = engine.encodeIslandBlueprint(islandId, gallerySlug, stripCrossIslandWrites)

    fun previewImportBlueprint(
        payload: String,
        locale: String = "zh-CN",
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiBlueprintImportPreview = engine.previewImportBlueprint(payload, locale, nowMs, tzOffsetSecs)

    fun commitImportBlueprint(
        payload: String,
        locale: String = "zh-CN",
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiIslandSummary = engine.commitImportBlueprint(payload, locale, nowMs, tzOffsetSecs)

    // --- v0.5.0 Talk, Markdown/10s Data-to-Island, Layout Editor, Evolution, Theme Packs ---

    override fun classifyTalkIntent(
        islandId: String,
        rawInput: String,
        lockedMode: FfiTalkMode?,
    ): FfiTalkIntentResult = engine.classifyTalkIntent(islandId, rawInput, lockedMode)

    override fun answerLocalDataQuestion(
        islandId: String,
        rawQuestion: String,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): FfiLocalQaAnswer = engine.answerLocalDataQuestion(islandId, rawQuestion, nowMs, tzOffsetSecs)

    fun exportIslandToMarkdownFolder(
        islandId: String,
        entity: String,
        folderPath: String,
        nowMs: Long = System.currentTimeMillis(),
    ): FfiMarkdownSyncReport = engine.exportIslandToMarkdownFolder(islandId, entity, folderPath, nowMs)

    fun syncIslandWithMarkdownFolder(
        islandId: String,
        entity: String,
        folderPath: String,
        policy: FfiMarkdownConflictPolicy,
        nowMs: Long = System.currentTimeMillis(),
    ): FfiMarkdownSyncReport = engine.syncIslandWithMarkdownFolder(islandId, entity, folderPath, policy, nowMs)

    fun previewDataToIslandWithRows(
        rawBytes: ByteArray,
        format: FfiDropDataFormat,
        titleHint: String? = null,
        themeOverride: String? = null,
        primitiveOverride: String? = null,
        islandNameOverride: String? = null,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiDataToIslandDetailedPreview = engine.previewDataToIslandWithRows(
        rawBytes,
        format,
        titleHint,
        themeOverride,
        primitiveOverride,
        islandNameOverride,
        nowMs,
        tzOffsetSecs,
    )

    fun previewMarkdownFolderToIsland(
        folderPath: String,
        themeOverride: String? = null,
        primitiveOverride: String? = null,
        islandNameOverride: String? = null,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiDataToIslandDetailedPreview = engine.previewMarkdownFolderToIsland(
        folderPath,
        themeOverride,
        primitiveOverride,
        islandNameOverride,
        nowMs,
        tzOffsetSecs,
    )

    fun createIslandFromData(
        rawBytes: ByteArray,
        format: FfiDropDataFormat,
        titleHint: String? = null,
        themeOverride: String? = null,
        primitiveOverride: String? = null,
        islandNameOverride: String? = null,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiDataToIslandCommitResult = engine.createIslandFromData(
        rawBytes,
        format,
        titleHint,
        themeOverride,
        primitiveOverride,
        islandNameOverride,
        nowMs,
        tzOffsetSecs,
    )

    fun createIslandFromMarkdownFolder(
        folderPath: String,
        themeOverride: String? = null,
        primitiveOverride: String? = null,
        islandNameOverride: String? = null,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): FfiDataToIslandCommitResult = engine.createIslandFromMarkdownFolder(
        folderPath,
        themeOverride,
        primitiveOverride,
        islandNameOverride,
        nowMs,
        tzOffsetSecs,
    )

    fun applyLayoutTweak(req: FfiLayoutTweakRequest): FfiLayoutTweakResult = engine.applyLayoutTweak(req)

    fun listEvolutionFrames(islandId: String): List<FfiEvolutionFrame> = engine.listEvolutionFrames(islandId)

    fun forkIslandFromRevision(req: FfiForkIslandRequest): FfiForkIslandResult = engine.forkIslandFromRevision(req)

    fun validateThemePackJson(rawJson: String): FfiThemePackValidationResult = engine.validateThemePackJson(rawJson)

    fun importThemePack(rawJson: String, nowMs: Long = System.currentTimeMillis()): FfiStoredThemePack =
        engine.importThemePack(rawJson, nowMs)

    fun listThemePacks(): List<FfiStoredThemePack> = engine.listThemePacks()

    fun deleteThemePack(packId: String): Boolean = engine.deleteThemePack(packId)

    fun applyThemePackToIsland(
        islandId: String,
        packId: String,
        nowMs: Long = System.currentTimeMillis(),
    ): FfiRevisionInfo = engine.applyThemePackToIsland(islandId, packId, nowMs)

    fun clearIslandThemePack(
        islandId: String,
        nowMs: Long = System.currentTimeMillis(),
    ): FfiRevisionInfo = engine.clearIslandThemePack(islandId, nowMs)

    // --- v0.5.0 Agent Loop Phase-0 Engine Contracts ---

    fun agentSystemPrompt(): String = uniffi.holm_ffi.agentSystemPrompt()

    fun agentToolSchemasJson(profile: uniffi.holm_ffi.FfiAgentToolProfile): String =
        uniffi.holm_ffi.agentToolSchemasJson(profile)

    fun agentCompactToolsMenu(profile: uniffi.holm_ffi.FfiAgentToolProfile): String =
        uniffi.holm_ffi.agentCompactToolsMenu(profile)

    private fun app.holm.agent.SessionEntryMode.toFfi(): FfiSessionEntryMode = when (this) {
        app.holm.agent.SessionEntryMode.TALK_BAR -> FfiSessionEntryMode.TALK_BAR
        app.holm.agent.SessionEntryMode.CREATE_ISLAND -> FfiSessionEntryMode.CREATE_ISLAND
        app.holm.agent.SessionEntryMode.SHAPE_ISLAND -> FfiSessionEntryMode.SHAPE_ISLAND
        app.holm.agent.SessionEntryMode.SHAPE_NODE -> FfiSessionEntryMode.SHAPE_NODE
        app.holm.agent.SessionEntryMode.RECORD_FOCUS -> FfiSessionEntryMode.RECORD_FOCUS
    }

    private fun FfiSessionEntryMode.toKotlin(): app.holm.agent.SessionEntryMode = when (this) {
        FfiSessionEntryMode.TALK_BAR -> app.holm.agent.SessionEntryMode.TALK_BAR
        FfiSessionEntryMode.CREATE_ISLAND -> app.holm.agent.SessionEntryMode.CREATE_ISLAND
        FfiSessionEntryMode.SHAPE_ISLAND -> app.holm.agent.SessionEntryMode.SHAPE_ISLAND
        FfiSessionEntryMode.SHAPE_NODE -> app.holm.agent.SessionEntryMode.SHAPE_NODE
        FfiSessionEntryMode.RECORD_FOCUS -> app.holm.agent.SessionEntryMode.RECORD_FOCUS
    }

    /**
     * Mode-narrowed tool schemas JSON (Design v2 §2.2.4).
     */
    fun agentToolSchemasJsonForMode(
        profile: uniffi.holm_ffi.FfiAgentToolProfile,
        mode: app.holm.agent.SessionEntryMode,
    ): String = uniffi.holm_ffi.agentToolSchemasJsonForMode(profile, mode.toFfi())

    /**
     * Mode-narrowed compact tools menu (Design v2 §2.2.4).
     */
    fun agentCompactToolsMenuForMode(
        profile: uniffi.holm_ffi.FfiAgentToolProfile,
        mode: app.holm.agent.SessionEntryMode,
    ): String = uniffi.holm_ffi.agentCompactToolsMenuForMode(profile, mode.toFfi())

    /**
     * Builds the token-budgeted Turn-1 context envelope for all 5 entry modes (Design v2 §2.2).
     */
    fun buildSessionEntryContext(
        req: app.holm.agent.SessionEntryRequest,
    ): app.holm.agent.SessionEntryContext {
        val ctx = engine.buildSessionEntryContext(
            FfiSessionEntryRequest(
                mode = req.mode.toFfi(),
                activeIslandId = req.activeIslandId,
                focusedNodeId = req.focusedNodeId,
                focusedRecordId = req.focusedRecordId,
                focusedEntity = req.focusedEntity,
                focusedDisplayLabel = req.focusedDisplayLabel,
                includeMemories = req.includeMemories,
                locale = req.locale,
                nowMs = req.nowMs,
                tzOffsetSecs = req.tzOffsetSecs,
            ),
        )
        return app.holm.agent.SessionEntryContext(
            mode = ctx.mode.toKotlin(),
            contextEnvelope = ctx.contextEnvelope,
            allowedToolNames = ctx.allowedToolNames,
            injectedMemories = ctx.injectedMemories.map { mem ->
                app.holm.agent.InjectedMemoryRef(
                    memoryId = mem.memoryId,
                    category = mem.category,
                    content = mem.content,
                )
            },
            activeIslandName = ctx.activeIslandName,
            estimatedTokens = ctx.estimatedTokens.toInt(),
        )
    }

    /**
     * Renders a staged `HolmAgentSession` sandbox preview into a live `FfiResolvedArena` (Design v2 §2.3.3).
     */
    fun renderAgentSandboxPreview(
        previewId: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): uniffi.holm_ffi.FfiResolvedArena? {
        if (previewId.isBlank()) return null
        return runCatching { engine.renderAgentSandboxPreview(previewId, nowMs, tzOffsetSecs) }.getOrNull()
    }

    fun dispatchAgentTool(
        ctx: uniffi.holm_ffi.FfiAgentToolContext,
        toolName: String,
        argsJson: String,
    ): uniffi.holm_ffi.FfiAgentToolOutput = engine.dispatchAgentTool(ctx, toolName, argsJson)

    fun undoAgentAction(
        undoToken: String,
        nowMs: Long = System.currentTimeMillis(),
    ): Boolean = engine.undoAgentAction(undoToken, nowMs)

    fun confirmAgentBatchMutation(
        previewId: String,
        nowMs: Long = System.currentTimeMillis(),
    ): String = engine.confirmAgentBatchMutation(previewId, nowMs)

    fun confirmAgentSandboxPreview(
        previewId: String,
        nowMs: Long = System.currentTimeMillis(),
    ): uniffi.holm_ffi.FfiAgentSandboxCommitResult = engine.confirmAgentSandboxPreview(previewId, nowMs)

    fun discardAgentSandboxPreview(
        previewId: String,
    ): Boolean = engine.discardAgentSandboxPreview(previewId)

    fun confirmAgentExportHtml(
        previewId: String,
        targetPath: String,
        allowedRoots: List<String>,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): String = engine.confirmAgentExportHtml(previewId, targetPath, allowedRoots, nowMs, tzOffsetSecs)

    fun confirmAgentSyncMarkdown(
        previewId: String,
        targetFolder: String,
        allowedRoots: List<String>,
        nowMs: Long = System.currentTimeMillis(),
    ): String = engine.confirmAgentSyncMarkdown(previewId, targetFolder, allowedRoots, nowMs)

    fun createAgentSession(
        islandId: String?,
        title: String,
        nowMs: Long = System.currentTimeMillis(),
    ): uniffi.holm_ffi.FfiAgentSession = engine.createAgentSession(islandId, title, nowMs)

    fun getActiveAgentSession(islandId: String?): uniffi.holm_ffi.FfiAgentSession? =
        engine.getActiveAgentSession(islandId)

    fun listAgentSessions(islandId: String?, limit: UInt = 20u): List<uniffi.holm_ffi.FfiAgentSession> =
        engine.listAgentSessions(islandId, limit)

    fun deleteAgentSession(sessionId: String): Boolean = engine.deleteAgentSession(sessionId)

    fun appendAgentMessage(
        sessionId: String,
        role: String,
        contentText: String,
        toolCallsJson: String? = null,
        toolCallId: String? = null,
        toolName: String? = null,
        uiMetaJson: String? = null,
        nowMs: Long = System.currentTimeMillis(),
    ): uniffi.holm_ffi.FfiAgentMessage = engine.appendAgentMessage(
        sessionId,
        role,
        contentText,
        toolCallsJson,
        toolCallId,
        toolName,
        uiMetaJson,
        nowMs,
    )

    fun listAgentMessages(sessionId: String): List<uniffi.holm_ffi.FfiAgentMessage> =
        engine.listAgentMessages(sessionId)

    fun listAgentTodos(
        statusFilter: String? = null,
        islandId: String? = null,
        limit: UInt = 30u,
    ): List<uniffi.holm_ffi.FfiAgentTodo> = engine.listAgentTodos(statusFilter, islandId, limit)

    fun createAgentTodo(
        title: String,
        note: String? = null,
        islandId: String? = null,
        dueAtMs: Long? = null,
        nowMs: Long = System.currentTimeMillis(),
    ): uniffi.holm_ffi.FfiAgentTodo = engine.createAgentTodo(title, note, islandId, dueAtMs, nowMs)

    fun updateAgentTodoStatus(
        todoId: String,
        status: String,
        nowMs: Long = System.currentTimeMillis(),
    ): Boolean = engine.updateAgentTodoStatus(todoId, status, nowMs)

    fun buildSmartFormPromptContext(
        islandId: String,
        entity: String,
        mode: uniffi.holm_ffi.FfiSmartFormMode,
        userInput: String,
        currentValuesJson: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): String = engine.buildSmartFormPromptContext(
        islandId,
        entity,
        mode,
        userInput,
        currentValuesJson,
        nowMs,
        tzOffsetSecs,
    )

    fun validateAndMergeSmartFormFill(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawModelJson: String,
    ): uniffi.holm_ffi.FfiSmartFormFillResult =
        engine.validateAndMergeSmartFormFill(islandId, entity, currentValuesJson, rawModelJson)

    fun extractSmartFormOffline(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawText: String,
        nowMs: Long = System.currentTimeMillis(),
        tzOffsetSecs: Int = currentTzOffsetSecs(),
    ): uniffi.holm_ffi.FfiSmartFormFillResult =
        engine.extractSmartFormOffline(islandId, entity, currentValuesJson, rawText, nowMs, tzOffsetSecs)

    /**
     * Exposes a JVM-testable bridge matching `HolmAgentSession`'s engine contract.
     * Note: keeps image persistence purely inside `storageBaseDir()` via `saveMediaAttachment`.
     */
    fun asAgentEngineBridge(): app.holm.agent.AgentEngineBridge = object : app.holm.agent.AgentEngineBridge {
        override fun agentSystemPrompt(): String = this@HolmAndroidEngine.agentSystemPrompt()

        override fun agentToolSchemasJson(profile: uniffi.holm_ffi.FfiAgentToolProfile): String =
            this@HolmAndroidEngine.agentToolSchemasJson(profile)

        override fun agentCompactToolsMenu(profile: uniffi.holm_ffi.FfiAgentToolProfile): String =
            this@HolmAndroidEngine.agentCompactToolsMenu(profile)

        override fun dispatchAgentTool(
            ctx: uniffi.holm_ffi.FfiAgentToolContext,
            toolName: String,
            argsJson: String,
        ): uniffi.holm_ffi.FfiAgentToolOutput =
            this@HolmAndroidEngine.dispatchAgentTool(ctx, toolName, argsJson)

        override fun undoAgentAction(undoToken: String, nowMs: Long): Boolean =
            this@HolmAndroidEngine.undoAgentAction(undoToken, nowMs)

        override fun confirmAgentBatchMutation(previewId: String, nowMs: Long): String =
            this@HolmAndroidEngine.confirmAgentBatchMutation(previewId, nowMs)

        override fun confirmAgentSandboxPreview(
            previewId: String,
            nowMs: Long,
        ): uniffi.holm_ffi.FfiAgentSandboxCommitResult =
            this@HolmAndroidEngine.confirmAgentSandboxPreview(previewId, nowMs)

        override fun discardAgentSandboxPreview(previewId: String): Boolean =
            this@HolmAndroidEngine.discardAgentSandboxPreview(previewId)

        override fun confirmAgentExportHtml(
            previewId: String,
            targetPath: String,
            allowedRoots: List<String>,
            nowMs: Long,
            tzOffsetSecs: Int,
        ): String = this@HolmAndroidEngine.confirmAgentExportHtml(
            previewId,
            targetPath,
            allowedRoots,
            nowMs,
            tzOffsetSecs,
        )

        override fun confirmAgentSyncMarkdown(
            previewId: String,
            targetFolder: String,
            allowedRoots: List<String>,
            nowMs: Long,
        ): String = this@HolmAndroidEngine.confirmAgentSyncMarkdown(
            previewId,
            targetFolder,
            allowedRoots,
            nowMs,
        )

        override fun createAgentSession(
            islandId: String?,
            title: String,
            nowMs: Long,
        ): uniffi.holm_ffi.FfiAgentSession =
            this@HolmAndroidEngine.createAgentSession(islandId, title, nowMs)

        override fun getActiveAgentSession(islandId: String?): uniffi.holm_ffi.FfiAgentSession? =
            this@HolmAndroidEngine.getActiveAgentSession(islandId)

        override fun listAgentSessions(
            islandId: String?,
            limit: UInt,
        ): List<uniffi.holm_ffi.FfiAgentSession> =
            this@HolmAndroidEngine.listAgentSessions(islandId, limit)

        override fun deleteAgentSession(sessionId: String): Boolean =
            this@HolmAndroidEngine.deleteAgentSession(sessionId)

        override fun appendAgentMessage(
            sessionId: String,
            role: String,
            contentText: String,
            toolCallsJson: String?,
            toolCallId: String?,
            toolName: String?,
            uiMetaJson: String?,
            nowMs: Long,
        ): uniffi.holm_ffi.FfiAgentMessage = this@HolmAndroidEngine.appendAgentMessage(
            sessionId,
            role,
            contentText,
            toolCallsJson,
            toolCallId,
            toolName,
            uiMetaJson,
            nowMs,
        )

        override fun listAgentMessages(sessionId: String): List<uniffi.holm_ffi.FfiAgentMessage> =
            this@HolmAndroidEngine.listAgentMessages(sessionId)

        override fun listAgentTodos(
            statusFilter: String?,
            islandId: String?,
            limit: UInt,
        ): List<uniffi.holm_ffi.FfiAgentTodo> =
            this@HolmAndroidEngine.listAgentTodos(statusFilter, islandId, limit)

        override fun createAgentTodo(
            title: String,
            note: String?,
            islandId: String?,
            dueAtMs: Long?,
            nowMs: Long,
        ): uniffi.holm_ffi.FfiAgentTodo =
            this@HolmAndroidEngine.createAgentTodo(title, note, islandId, dueAtMs, nowMs)

        override fun updateAgentTodoStatus(todoId: String, status: String, nowMs: Long): Boolean =
            this@HolmAndroidEngine.updateAgentTodoStatus(todoId, status, nowMs)

        override fun islandDisplayName(islandId: String): String? =
            runCatching { this@HolmAndroidEngine.listIslands().firstOrNull { it.islandId == islandId }?.name }.getOrNull()

        override fun savePendingImage(bytes: app.holm.agent.AgentPendingImage, nowMs: Long): String? {
            bytes.attachmentId?.let { return it }
            val root = storageBaseDir()
            if (root.isBlank()) return null
            return runCatching {
                saveMediaAttachment(
                    attachmentsRoot = root,
                    mainBytes = bytes.mainJpegBytes,
                    thumbBytes = bytes.thumbJpegBytes,
                    width = bytes.width.toUInt(),
                    height = bytes.height.toUInt(),
                    nowMs = nowMs,
                ).attachmentId
            }.getOrNull()
        }

        override fun preparePinMiniWidget(
            islandId: String,
            payload: app.holm.agent.MiniWidgetPayload,
            nowMs: Long,
        ): app.holm.agent.PinMiniWidgetPreview =
            this@HolmAndroidEngine.preparePinMiniWidget(islandId, payload, nowMs)

        override fun dispatchReadonlyRoutineToolCall(
            ctx: uniffi.holm_ffi.FfiAgentToolContext,
            toolName: String,
            argsJson: String,
        ): uniffi.holm_ffi.FfiAgentToolOutput =
            this@HolmAndroidEngine.dispatchReadonlyRoutineToolCall(ctx, toolName, argsJson)

        override fun listAgentRoutines(
            islandId: String?,
            enabledOnly: Boolean,
        ): List<uniffi.holm_ffi.FfiAgentRoutine> =
            this@HolmAndroidEngine.listAgentRoutines(islandId, enabledOnly)

        override fun upsertAgentRoutine(
            input: uniffi.holm_ffi.FfiUpsertAgentRoutineInput,
        ): uniffi.holm_ffi.FfiAgentRoutine =
            this@HolmAndroidEngine.upsertAgentRoutine(input)

        override fun setAgentRoutineEnabled(routineId: String, enabled: Boolean): Boolean =
            this@HolmAndroidEngine.setAgentRoutineEnabled(routineId, enabled)

        override fun deleteAgentRoutine(routineId: String): Boolean =
            this@HolmAndroidEngine.deleteAgentRoutine(routineId)

        override fun listAgentRoutineRuns(
            status: String?,
            limit: UInt,
        ): List<uniffi.holm_ffi.FfiAgentRoutineRun> =
            this@HolmAndroidEngine.listAgentRoutineRuns(status, limit)

        override fun updateAgentRoutineRunStatus(runId: String, status: String): Boolean =
            this@HolmAndroidEngine.updateAgentRoutineRunStatus(runId, status)

        override fun buildSessionEntryContext(
            req: app.holm.agent.SessionEntryRequest,
        ): app.holm.agent.SessionEntryContext =
            this@HolmAndroidEngine.buildSessionEntryContext(req)

        override fun agentToolSchemasJsonForMode(
            profile: uniffi.holm_ffi.FfiAgentToolProfile,
            mode: app.holm.agent.SessionEntryMode,
        ): String = this@HolmAndroidEngine.agentToolSchemasJsonForMode(profile, mode)

        override fun agentCompactToolsMenuForMode(
            profile: uniffi.holm_ffi.FfiAgentToolProfile,
            mode: app.holm.agent.SessionEntryMode,
        ): String = this@HolmAndroidEngine.agentCompactToolsMenuForMode(profile, mode)

        override fun renderAgentSandboxPreview(
            previewId: String,
            nowMs: Long,
            tzOffsetSecs: Int,
        ): uniffi.holm_ffi.FfiResolvedArena? =
            this@HolmAndroidEngine.renderAgentSandboxPreview(previewId, nowMs, tzOffsetSecs)

        override fun extractMemoryCandidatesFromPrompt(
            prompt: String,
        ): List<app.holm.agent.AgentMemorySuggestion> {
            val isZh = java.util.Locale.getDefault().language.startsWith("zh")
            return runCatching { this@HolmAndroidEngine.extractMemoryCandidatesFromPrompt(prompt) }
                .getOrDefault(emptyList())
                .map { cand ->
                    app.holm.agent.AgentMemorySuggestion(
                        keySlug = cand.keySlug,
                        category = cand.category.name.lowercase(),
                        content = if (isZh) cand.contentZh else cand.contentEn.ifBlank { cand.contentZh },
                        reason = if (isZh) cand.reasonZh else cand.reasonEn.ifBlank { cand.reasonZh },
                    )
                }
        }

        override fun listActiveShaperMemorySlugs(): Set<String> =
            runCatching { this@HolmAndroidEngine.listShaperMemories(includeDisabled = true).map { it.keySlug }.toSet() }
                .getOrDefault(emptySet())

        override fun saveOptInMemory(
            suggestion: app.holm.agent.AgentMemorySuggestion,
            nowMs: Long,
        ): Boolean = runCatching {
            val cat = when (suggestion.category.lowercase()) {
                "unit_threshold" -> uniffi.holm_ffi.FfiMemoryCategory.UNIT_THRESHOLD
                "favorite_instruction" -> uniffi.holm_ffi.FfiMemoryCategory.FAVORITE_INSTRUCTION
                else -> uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT
            }
            val offCat = when (cat) {
                uniffi.holm_ffi.FfiMemoryCategory.UNIT_THRESHOLD -> uniffi.holm_ffi.FfiOfflineMemoryCategory.UNIT_THRESHOLD
                uniffi.holm_ffi.FfiMemoryCategory.FAVORITE_INSTRUCTION -> uniffi.holm_ffi.FfiOfflineMemoryCategory.FAVORITE_INSTRUCTION
                uniffi.holm_ffi.FfiMemoryCategory.STYLE_LAYOUT -> uniffi.holm_ffi.FfiOfflineMemoryCategory.STYLE_LAYOUT
            }
            val safeSlug = suggestion.keySlug.takeIf { it.isNotBlank() }
                ?: this@HolmAndroidEngine.autoMemoryKeySlug(offCat, suggestion.content)
            this@HolmAndroidEngine.upsertShaperMemory(
                memoryId = null,
                category = cat,
                keySlug = safeSlug,
                content = suggestion.content,
                enabled = true,
                nowMs = nowMs,
            )
            true
        }.getOrDefault(false)

        override fun setShaperMemoryEnabled(memoryId: String, enabled: Boolean): Boolean =
            runCatching {
                val nowMs = System.currentTimeMillis()
                val existing = this@HolmAndroidEngine.listShaperMemories(includeDisabled = true)
                    .firstOrNull { it.memoryId == memoryId || it.keySlug == memoryId }
                    ?: return@runCatching false
                this@HolmAndroidEngine.upsertShaperMemory(
                    memoryId = existing.memoryId,
                    category = existing.category,
                    keySlug = existing.keySlug,
                    content = existing.content,
                    enabled = enabled,
                    nowMs = nowMs,
                )
                true
            }.getOrDefault(false)

        override fun deleteShaperMemory(memoryId: String): Boolean = runCatching {
            val resolvedId = this@HolmAndroidEngine.listShaperMemories(includeDisabled = true)
                .firstOrNull { it.memoryId == memoryId || it.keySlug == memoryId }
                ?.memoryId ?: memoryId
            this@HolmAndroidEngine.deleteShaperMemory(resolvedId, System.currentTimeMillis())
            true
        }.getOrDefault(false)
    }

    fun asSmartFormEngineBridge(): app.holm.agent.SmartFormEngineBridge = object : app.holm.agent.SmartFormEngineBridge {
        override fun buildPromptContext(
            islandId: String,
            entity: String,
            mode: uniffi.holm_ffi.FfiSmartFormMode,
            userInput: String,
            currentValuesJson: String,
            nowMs: Long,
            tzOffsetSecs: Int,
        ): String = this@HolmAndroidEngine.buildSmartFormPromptContext(
            islandId,
            entity,
            mode,
            userInput,
            currentValuesJson,
            nowMs,
            tzOffsetSecs,
        )

        override fun validateAndMerge(
            islandId: String,
            entity: String,
            currentValuesJson: String,
            rawModelJson: String,
        ): uniffi.holm_ffi.FfiSmartFormFillResult = this@HolmAndroidEngine.validateAndMergeSmartFormFill(
            islandId,
            entity,
            currentValuesJson,
            rawModelJson,
        )

        override fun extractOffline(
            islandId: String,
            entity: String,
            currentValuesJson: String,
            rawText: String,
            nowMs: Long,
            tzOffsetSecs: Int,
        ): uniffi.holm_ffi.FfiSmartFormFillResult = this@HolmAndroidEngine.extractSmartFormOffline(
            islandId,
            entity,
            currentValuesJson,
            rawText,
            nowMs,
            tzOffsetSecs,
        )
    }

    // --- v0.6.0 Routines, Pin Mini-Widget, Today Space & Cover Attachment ---

    fun dispatchReadonlyRoutineToolCall(
        ctx: uniffi.holm_ffi.FfiAgentToolContext,
        toolName: String,
        argsJson: String,
    ): uniffi.holm_ffi.FfiAgentToolOutput =
        engine.dispatchReadonlyRoutineToolCall(ctx, toolName, argsJson)

    /**
     * Stages a Gate 1–4 + `dry_run_preview` validated `pin_mini_widget` sandbox preview directly
     * through Rust FFI `prepare_pin_mini_widget`. Never silently mutates the live island HEAD revision.
     */
    fun preparePinMiniWidget(
        islandId: String,
        payload: app.holm.agent.MiniWidgetPayload,
        nowMs: Long = System.currentTimeMillis(),
    ): app.holm.agent.PinMiniWidgetPreview {
        val targetId = islandId.ifBlank { payload.targetIslandId }
        require(payload.isSafeForUiMeta()) {
            "Mini-widget payload rejected by safety checks (size or forbidden content)"
        }
        val payloadJson = payload.toRustMiniWidgetPayloadJson(targetId)
        val tz = currentTzOffsetSecs()
        val out = runCatching {
            engine.preparePinMiniWidget(
                islandId = targetId,
                payloadJson = payloadJson,
                nowMs = nowMs,
                tzOffsetSecs = tz,
            )
        }.getOrNull()
        val isZh = java.util.Locale.getDefault().language.startsWith("zh")
        val passed = out?.ok == true && !out.previewId.isNullOrBlank()
        val summary = if (passed) {
            if (isZh) "将「${payload.title}」钉到首页" else "Pin \"${payload.title}\" to home"
        } else {
            if (isZh) "「${payload.title}」暂无法钉到首页" else "Could not prepare preview for \"${payload.title}\""
        }
        return app.holm.agent.PinMiniWidgetPreview(
            previewId = out?.previewId?.takeIf { passed },
            islandId = targetId,
            title = payload.title,
            patchBundleJson = out?.payloadJson ?: "{}",
            summary = summary,
            dryRunPassed = passed,
        )
    }

    /**
     * Persists a metadata-stripped cover image (PNG main + white-background JPEG thumbnail) inside
     * private local storage. Returns the 64-hex `attachment_id`.
     */
    fun saveCoverAttachment(
        mainBytes: ByteArray,
        thumbBytes: ByteArray,
        width: Int,
        height: Int,
        nowMs: Long = System.currentTimeMillis(),
    ): FfiMediaAttachmentMeta? {
        val root = storageBaseDir()
        if (root.isBlank()) return null
        return runCatching {
            engine.saveMediaAttachment(
                attachmentsRoot = root,
                mainBytes = mainBytes,
                thumbBytes = thumbBytes,
                width = width.toUInt(),
                height = height.toUInt(),
                nowMs = nowMs,
            )
        }.getOrNull()
    }

    /**
     * Commits `IslandMeta.cover_attachment_id` via Rust `patch_island` + `confirmAgentSandboxPreview`
     * so the 64-hex cover ID lives inside HEAD `revisions.ir_json` (protected from 7-day GC).
     */
    fun updateIslandCoverAttachmentId(
        islandId: String,
        attachmentId: String,
        nowMs: Long = System.currentTimeMillis(),
    ): Boolean {
        if (attachmentId.length != 64 || !attachmentId.all { it in '0'..'9' || it in 'a'..'f' }) {
            return false
        }
        val ops = org.json.JSONArray().put(
            org.json.JSONObject()
                .put("op", "meta.update")
                .put(
                    "patch",
                    org.json.JSONObject().put("cover_attachment_id", attachmentId),
                ),
        )
        val ctx = uniffi.holm_ffi.FfiAgentToolContext(
            activeIslandId = islandId,
            focusedNodeId = null,
            focusedRecordId = null,
            attachedImageRef = null,
            allowedExportRoots = emptyList(),
            sessionId = null,
            nowMs = nowMs,
            tzOffsetSecs = currentTzOffsetSecs(),
            locale = java.util.Locale.getDefault().toLanguageTag(),
            runMutationCount = 0u,
            platformUsesFilePicker = true,
            userTurnText = null,
            userTurnHasImage = false,
        )
        val stagedArgs = org.json.JSONObject()
            .put("island_id", islandId)
            .put("summary", "Update island cover")
            .put("ops", ops)
            .toString()
        val staged = runCatching {
            engine.dispatchAgentTool(ctx, "patch_island", stagedArgs)
        }.getOrNull() ?: return false
        val previewId = staged.previewId ?: return false
        if (!staged.ok) return false
        return runCatching {
            engine.confirmAgentSandboxPreview(previewId, nowMs)
            true
        }.getOrDefault(false)
    }

    fun listAgentRoutines(
        islandId: String? = null,
        enabledOnly: Boolean = false,
    ): List<uniffi.holm_ffi.FfiAgentRoutine> = engine.listAgentRoutines(islandId, enabledOnly)

    fun upsertAgentRoutine(
        input: uniffi.holm_ffi.FfiUpsertAgentRoutineInput,
    ): uniffi.holm_ffi.FfiAgentRoutine = engine.upsertAgentRoutine(input)

    fun setAgentRoutineEnabled(routineId: String, enabled: Boolean): Boolean =
        engine.setAgentRoutineEnabled(routineId, enabled)

    fun deleteAgentRoutine(routineId: String): Boolean = engine.deleteAgentRoutine(routineId)

    fun listAgentRoutineRuns(
        status: String? = null,
        limit: UInt = 50u,
    ): List<uniffi.holm_ffi.FfiAgentRoutineRun> = engine.listAgentRoutineRuns(status, limit)

    fun updateAgentRoutineRunStatus(runId: String, status: String): Boolean =
        engine.updateAgentRoutineRunStatus(runId, status)

    fun listTodaySpacePins(): List<uniffi.holm_ffi.FfiTodaySpacePin> = engine.listTodaySpacePins()

    fun upsertTodaySpacePin(
        islandId: String,
        sortOrder: Long,
        tileSpan: String,
        showLiveVector: Boolean,
    ): uniffi.holm_ffi.FfiTodaySpacePin =
        engine.upsertTodaySpacePin(islandId, sortOrder, tileSpan, showLiveVector)

    fun removeTodaySpacePin(islandId: String): Boolean = engine.removeTodaySpacePin(islandId)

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
