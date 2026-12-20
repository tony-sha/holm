import Foundation
import HolmCoreFFI

// MARK: - Persistent-device-id initialisers

public extension LiveHolmEngineClient {
    /// Opens or creates a file-backed database whose HLC `node_id` is pinned to the install's stable
    /// sync `deviceId` (`SyncIdentityVault.loadOrCreateDeviceId()`). The id must be resolved BEFORE
    /// opening the engine so every oplog entry and revision of this install carries the same node id.
    init(
        dbPath: String,
        deviceId: String,
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
        tzOffsetProvider: @escaping @Sendable () -> Int32 = { Int32(TimeZone.current.secondsFromGMT()) }
    ) throws {
        let engine: HolmEngine
        do {
            engine = try HolmEngine.openWithDeviceId(dbPath: dbPath, deviceId: deviceId)
        } catch {
            throw Self.mapError(error)
        }
        self.init(engine: engine, nowMsProvider: nowMsProvider, tzOffsetProvider: tzOffsetProvider)
    }
}

// MARK: - HolmSyncEngineClient

/// Bridges the 9 instance-level sync FFI methods. The actor executes the synchronous Rust/SQLite work on
/// its own cooperative executor, so callers on `@MainActor` (e.g. `SyncCoordinator`) only suspend.
extension LiveHolmEngineClient: HolmSyncEngineClient {
    public func syncPreparePush(deviceId: String, masterKey: Data) async throws -> [EncryptedDeltaBlob] {
        do {
            return try engine
                .syncPreparePush(deviceId: deviceId, masterKey: masterKey)
                .map { blob in
                    EncryptedDeltaBlob(fileName: blob.fileName, bytes: blob.bytes, opIds: blob.opIds)
                }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncPreparePushWithOptions(
        deviceId: String,
        masterKey: Data,
        includeGlobalPrefs: Bool
    ) async throws -> [EncryptedDeltaBlob] {
        do {
            return try engine
                .syncPreparePushWithOptions(
                    deviceId: deviceId,
                    masterKey: masterKey,
                    includeGlobalPrefs: includeGlobalPrefs
                )
                .map { blob in
                    EncryptedDeltaBlob(fileName: blob.fileName, bytes: blob.bytes, opIds: blob.opIds)
                }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncRescanQuarantinedV2Once() async throws -> [String] {
        do {
            return try engine.syncRescanQuarantinedV2Once()
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncMarkPushed(opIds: [String], nowMs: Int64) async throws -> UInt64 {
        do {
            return try engine.syncMarkPushed(opIds: opIds, nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncIngestRemoteBlobs(
        blobs: [RemoteSyncBlobInput],
        masterKey: Data,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> SyncApplyReport {
        let ffiBlobs = blobs.map { FfiRemoteSyncBlob(name: $0.name, bytes: $0.bytes, etag: $0.etag) }
        do {
            let report = try engine.syncIngestRemoteBlobs(
                blobs: ffiBlobs,
                masterKey: masterKey,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapSyncApplyReport(report)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncListDownloadedBlobs() async throws -> [String] {
        do {
            return try engine.syncListDownloadedBlobs()
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncMarkBlobsDownloaded(_ records: [DownloadedBlobRecord], nowMs: Int64) async throws {
        let ffiRecords = records.map { record in
            FfiDownloadedBlobRecord(
                blobName: record.blobName,
                etag: record.etag,
                sizeBytes: record.sizeBytes,
                status: Self.toFfiDownloadedStatus(record.status)
            )
        }
        do {
            try engine.syncMarkBlobsDownloaded(blobs: ffiRecords, nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncListRevisionBranches(islandId: String) async throws -> [RevisionBranchInfo] {
        do {
            return try engine.syncListRevisionBranches(islandId: islandId).map(Self.mapRevisionBranch)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncResolveRevisionBranch(branchRevId: String) async throws {
        do {
            try engine.syncResolveRevisionBranch(branchRevId: branchRevId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncPendingPushCount() async throws -> UInt64 {
        do {
            return try engine.syncPendingPushCount()
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncHasPushedOplog() async throws -> Bool {
        do {
            return try engine.syncHasPushedOplog()
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncSynthesizeFullOplogBaseline(nowMs: Int64) async throws -> UInt64 {
        do {
            return try engine.syncSynthesizeFullOplogBaseline(nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }
}

// MARK: - FFI <-> Swift DTO mapping

extension LiveHolmEngineClient {
    static func toFfiDownloadedStatus(_ status: DownloadedBlobStatus) -> FfiDownloadedBlobStatus {
        switch status {
        case .ingested: .ingested
        case .corruptQuarantined: .corruptQuarantined
        }
    }

    static func mapBlobFailureKind(_ kind: FfiSyncBlobFailureKind) -> SyncBlobFailureKind {
        switch kind {
        case .invalidFrame: .invalidFrame
        case .keyFingerprintMismatch: .keyFingerprintMismatch
        case .authenticationFailed: .authenticationFailed
        case .corruptPayload: .corruptPayload
        }
    }

    static func mapBranchStatus(_ status: FfiRevisionBranchStatus) -> RevisionBranchStatus {
        switch status {
        case .activeFork: .activeFork
        case .resolved: .resolved
        case .quarantined: .quarantined
        }
    }

    static func mapRevisionBranch(_ branch: FfiRevisionBranchInfo) -> RevisionBranchInfo {
        RevisionBranchInfo(
            branchRevId: branch.branchRevId,
            islandId: branch.islandId,
            baseRevId: branch.baseRevId,
            hlcTs: branch.hlcTs,
            deviceId: branch.deviceId,
            summary: branch.summary,
            status: mapBranchStatus(branch.status),
            diagnosticJson: branch.diagnosticJson,
            detectedAtMs: branch.detectedAtMs
        )
    }

    static func mapSyncApplyReport(_ report: FfiSyncApplyReport) -> SyncApplyReport {
        SyncApplyReport(
            appliedOpsCount: report.appliedOpsCount,
            skippedDuplicateOpsCount: report.skippedDuplicateOpsCount,
            pendingOpsCount: report.pendingOpsCount,
            affectedIslandIds: report.affectedIslandIds,
            newIslandIds: report.newIslandIds,
            schemaUpdatedIslandIds: report.schemaUpdatedIslandIds,
            quarantinedRevIds: report.quarantinedRevIds,
            newForkBranchRevIds: report.newForkBranchRevIds,
            schemaRecordConflicts: report.schemaRecordConflicts.map { conflict in
                SchemaRecordConflict(
                    islandId: conflict.islandId,
                    entity: conflict.entity,
                    fieldName: conflict.fieldName,
                    code: conflict.code,
                    hint: conflict.hint
                )
            },
            blobFailures: report.blobFailures.map { failure in
                SyncBlobFailure(
                    blobName: failure.blobName,
                    kind: mapBlobFailureKind(failure.kind),
                    message: failure.message
                )
            },
            warnings: report.warnings
        )
    }

    static func mapKeyBundle(_ bundle: FfiSyncKeyBundle) -> SyncKeyBundle {
        SyncKeyBundle(
            masterKey: bundle.masterKey,
            mnemonic: bundle.mnemonic,
            recoveryCode: bundle.recoveryCode,
            pairingURI: bundle.pairingUri,
            keyFingerprintHex: bundle.keyFingerprintHex
        )
    }
}

// MARK: - HolmSyncKeyService

/// Engine-less key helper backed by the top-level pure-Rust FFI functions
/// (`sync_generate_identity`, `sync_import_key_material`, `sync_describe_master_key`).
public struct LiveSyncKeyService: HolmSyncKeyService {
    public init() {}

    public func generateIdentity() throws -> SyncKeyBundle {
        do {
            return LiveHolmEngineClient.mapKeyBundle(try syncGenerateIdentity())
        } catch {
            throw Self.mapKeyError(error)
        }
    }

    public func importKeyMaterial(_ input: String) throws -> SyncKeyBundle {
        do {
            return LiveHolmEngineClient.mapKeyBundle(try syncImportKeyMaterial(input: input))
        } catch {
            throw Self.mapKeyError(error)
        }
    }

    public func describeMasterKey(_ masterKey: Data) throws -> SyncKeyBundle {
        do {
            return LiveHolmEngineClient.mapKeyBundle(try syncDescribeMasterKey(masterKey: masterKey))
        } catch {
            throw Self.mapKeyError(error)
        }
    }

    private static func mapKeyError(_ error: Error) -> SyncKeyError {
        if let keyError = error as? SyncKeyError {
            return keyError
        }
        if let ffiError = error as? HolmFfiError {
            switch ffiError {
            case let .InvalidInput(message),
                 let .Sync(message),
                 let .NotFound(message),
                 let .ValidationFailed(message),
                 let .Storage(message),
                 let .Runtime(message),
                 let .Bridge(message):
                return .invalidInput(message)
            }
        }
        return .invalidInput(error.localizedDescription)
    }
}
