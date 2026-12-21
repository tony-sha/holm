package app.holm.sync

import app.holm.core.HolmAndroidEngine
import app.holm.core.WebDavConfig
import app.holm.network.WebDavSyncClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.holm_ffi.FfiDownloadedBlobRecord
import uniffi.holm_ffi.FfiDownloadedBlobStatus
import uniffi.holm_ffi.FfiRemoteSyncBlob

data class SyncRunSummary(
    val appliedOps: ULong,
    val pushedBlobs: Int,
    val quarantinedCount: Int,
    val warnings: List<String>,
)

/**
 * Coordinates E2EE `.holmblob` push/pull across WebDAV and manual SAF files.
 * Supports `batch_version = 1` (island revisions/records) and optional `batch_version = 2` (global prefs).
 */
class SyncCoordinator(
    private val engine: HolmAndroidEngine,
    private val webDavClient: WebDavSyncClient = WebDavSyncClient(),
) {
    suspend fun syncWithWebDav(config: WebDavConfig): SyncRunSummary = withContext(Dispatchers.IO) {
        val masterKey = engine.keyStore.getSyncMasterKey()
            ?: error("Sync identity key is not configured")
        require(config.url.isNotBlank()) { "WebDAV URL is required" }

        val downloadedNames = engine.syncListDownloadedBlobs().toSet()
        val remoteList = webDavClient.listBlobs(config.url, config.username, config.password)
        val toFetch = remoteList.filter { it.name !in downloadedNames }

        val fetchedBlobs = mutableListOf<FfiRemoteSyncBlob>()
        for (desc in toFetch) {
            val (bytes, etag) = webDavClient.downloadBlob(
                baseUrl = config.url,
                username = config.username,
                password = config.password,
                blobName = desc.name,
            )
            fetchedBlobs.add(FfiRemoteSyncBlob(name = desc.name, bytes = bytes, etag = etag))
        }

        val nowMs = System.currentTimeMillis()
        var appliedOps = 0uL
        var quarantined = 0
        val warnings = mutableListOf<String>()

        if (fetchedBlobs.isNotEmpty()) {
            val report = engine.syncIngestRemoteBlobs(fetchedBlobs, masterKey, nowMs)
            appliedOps = report.appliedOpsCount
            quarantined = report.quarantinedRevIds.size
            warnings.addAll(report.warnings)

            val failedNames = report.blobFailures.map { it.blobName }.toSet()
            val records = fetchedBlobs.map { blob ->
                FfiDownloadedBlobRecord(
                    blobName = blob.name,
                    etag = blob.etag,
                    sizeBytes = blob.bytes.size.toLong(),
                    status = if (blob.name in failedNames) {
                        FfiDownloadedBlobStatus.CORRUPT_QUARANTINED
                    } else {
                        FfiDownloadedBlobStatus.INGESTED
                    },
                )
            }
            engine.syncMarkBlobsDownloaded(records, nowMs)
        }

        val outbound = engine.syncPreparePush(
            masterKey = masterKey,
            includeGlobalPrefsV2 = config.includeGlobalPrefsV2,
        )
        for (blob in outbound) {
            webDavClient.uploadBlob(
                baseUrl = config.url,
                username = config.username,
                password = config.password,
                blobName = blob.fileName,
                bytes = blob.bytes,
            )
            engine.syncMarkPushed(blob.opIds, nowMs)
        }

        SyncRunSummary(
            appliedOps = appliedOps,
            pushedBlobs = outbound.size,
            quarantinedCount = quarantined,
            warnings = warnings,
        )
    }

    suspend fun prepareSingleBatchForExport(includeGlobalPrefsV2: Boolean): Pair<String, ByteArray>? =
        withContext(Dispatchers.IO) {
            val masterKey = engine.keyStore.getSyncMasterKey()
                ?: error("Sync identity key is not configured")
            val blobs = engine.syncPreparePush(masterKey, includeGlobalPrefsV2)
            val first = blobs.firstOrNull() ?: return@withContext null
            engine.syncMarkPushed(first.opIds, System.currentTimeMillis())
            first.fileName to first.bytes
        }

    suspend fun importRawBlob(fileName: String, bytes: ByteArray): SyncRunSummary =
        withContext(Dispatchers.IO) {
            val masterKey = engine.keyStore.getSyncMasterKey()
                ?: error("Sync identity key is not configured")
            val nowMs = System.currentTimeMillis()
            val report = engine.syncIngestRemoteBlobs(
                blobs = listOf(FfiRemoteSyncBlob(name = fileName, bytes = bytes, etag = null)),
                masterKey = masterKey,
                nowMs = nowMs,
            )
            val failed = report.blobFailures.isNotEmpty()
            engine.syncMarkBlobsDownloaded(
                listOf(
                    FfiDownloadedBlobRecord(
                        blobName = fileName,
                        etag = null,
                        sizeBytes = bytes.size.toLong(),
                        status = if (failed) {
                            FfiDownloadedBlobStatus.CORRUPT_QUARANTINED
                        } else {
                            FfiDownloadedBlobStatus.INGESTED
                        },
                    ),
                ),
                nowMs,
            )
            SyncRunSummary(
                appliedOps = report.appliedOpsCount,
                pushedBlobs = 0,
                quarantinedCount = report.quarantinedRevIds.size,
                warnings = report.warnings,
            )
        }
}
