import Foundation

// MARK: - Sync DTOs (flat, mirrors the frozen UniFFI sync contract, §2.6)

/// One encrypted, immutable delta file produced by the Rust sync core.
/// `fileName` is strictly `"{max_hlc}-{device_id}.holmblob"`.
public struct EncryptedDeltaBlob: Sendable, Equatable, Hashable {
    public let fileName: String
    public let bytes: Data
    /// Op ids packed into this blob; passed back to `syncMarkPushed` after a successful upload.
    public let opIds: [String]

    public init(fileName: String, bytes: Data, opIds: [String]) {
        self.fileName = fileName
        self.bytes = bytes
        self.opIds = opIds
    }
}

/// A remote `.holmblob` handed to the Rust core for ingestion.
public struct RemoteSyncBlobInput: Sendable, Equatable, Hashable {
    public let name: String
    public let bytes: Data
    public let etag: String?

    public init(name: String, bytes: Data, etag: String? = nil) {
        self.name = name
        self.bytes = bytes
        self.etag = etag
    }
}

public enum DownloadedBlobStatus: String, Sendable, Equatable, Hashable, Codable {
    case ingested
    case corruptQuarantined
}

public struct DownloadedBlobRecord: Sendable, Equatable, Hashable {
    public let blobName: String
    public let etag: String?
    public let sizeBytes: Int64
    public let status: DownloadedBlobStatus

    public init(blobName: String, etag: String?, sizeBytes: Int64, status: DownloadedBlobStatus) {
        self.blobName = blobName
        self.etag = etag
        self.sizeBytes = sizeBytes
        self.status = status
    }
}

public enum SyncBlobFailureKind: String, Sendable, Equatable, Hashable, Codable {
    /// Frame header unreadable. Not recorded in the ledger (retry after key fix / upgrade).
    case invalidFrame
    /// Wrong `MasterKey`. Not recorded in the ledger.
    case keyFingerprintMismatch
    /// Poly1305 authentication failed. Not recorded in the ledger.
    case authenticationFailed
    /// Decrypted but unusable payload (zip bomb, bad JSON...). Recorded as `corruptQuarantined`.
    case corruptPayload

    /// Failures that must NOT be written to the downloaded ledger so a corrected key can retry them.
    public var isRetryableAfterFix: Bool {
        switch self {
        case .invalidFrame, .keyFingerprintMismatch, .authenticationFailed: true
        case .corruptPayload: false
        }
    }
}

public struct SyncBlobFailure: Sendable, Equatable, Hashable {
    public let blobName: String
    public let kind: SyncBlobFailureKind
    public let message: String

    public init(blobName: String, kind: SyncBlobFailureKind, message: String) {
        self.blobName = blobName
        self.kind = kind
        self.message = message
    }
}

/// Sanitised report of a remote record that does not fit the local head schema.
public struct SchemaRecordConflict: Sendable, Equatable, Hashable, Identifiable {
    public var id: String { "\(islandId)/\(entity)/\(fieldName)/\(code)" }
    public let islandId: String
    public let entity: String
    public let fieldName: String
    public let code: String
    public let hint: String

    public init(islandId: String, entity: String, fieldName: String, code: String, hint: String) {
        self.islandId = islandId
        self.entity = entity
        self.fieldName = fieldName
        self.code = code
        self.hint = hint
    }
}

public struct SyncApplyReport: Sendable, Equatable {
    public var appliedOpsCount: UInt64
    public var skippedDuplicateOpsCount: UInt64
    public var pendingOpsCount: UInt64
    /// Islands that received any remote change (records or revisions).
    public var affectedIslandIds: [String]
    /// Islands that did not exist locally before this ingest.
    public var newIslandIds: [String]
    /// Islands whose head schema changed.
    public var schemaUpdatedIslandIds: [String]
    /// Revisions that failed Gate 2/3 and were quarantined.
    public var quarantinedRevIds: [String]
    /// Branch revisions that became `active_fork` during this ingest.
    public var newForkBranchRevIds: [String]
    public var schemaRecordConflicts: [SchemaRecordConflict]
    public var blobFailures: [SyncBlobFailure]
    public var warnings: [String]

    public init(
        appliedOpsCount: UInt64 = 0,
        skippedDuplicateOpsCount: UInt64 = 0,
        pendingOpsCount: UInt64 = 0,
        affectedIslandIds: [String] = [],
        newIslandIds: [String] = [],
        schemaUpdatedIslandIds: [String] = [],
        quarantinedRevIds: [String] = [],
        newForkBranchRevIds: [String] = [],
        schemaRecordConflicts: [SchemaRecordConflict] = [],
        blobFailures: [SyncBlobFailure] = [],
        warnings: [String] = []
    ) {
        self.appliedOpsCount = appliedOpsCount
        self.skippedDuplicateOpsCount = skippedDuplicateOpsCount
        self.pendingOpsCount = pendingOpsCount
        self.affectedIslandIds = affectedIslandIds
        self.newIslandIds = newIslandIds
        self.schemaUpdatedIslandIds = schemaUpdatedIslandIds
        self.quarantinedRevIds = quarantinedRevIds
        self.newForkBranchRevIds = newForkBranchRevIds
        self.schemaRecordConflicts = schemaRecordConflicts
        self.blobFailures = blobFailures
        self.warnings = warnings
    }

    /// `true` when the local islands/records changed because of remote data.
    public var hasRemoteChanges: Bool {
        appliedOpsCount > 0 || !affectedIslandIds.isEmpty || !newIslandIds.isEmpty
    }
}

public enum RevisionBranchStatus: String, Sendable, Equatable, Hashable, Codable {
    case activeFork
    case resolved
    case quarantined
}

public struct RevisionBranchInfo: Sendable, Equatable, Hashable, Identifiable {
    public var id: String { branchRevId }
    public let branchRevId: String
    public let islandId: String
    public let baseRevId: String?
    public let hlcTs: String
    public let deviceId: String
    public let summary: String
    public let status: RevisionBranchStatus
    public let diagnosticJson: String?
    public let detectedAtMs: Int64

    public init(
        branchRevId: String,
        islandId: String,
        baseRevId: String?,
        hlcTs: String,
        deviceId: String,
        summary: String,
        status: RevisionBranchStatus,
        diagnosticJson: String? = nil,
        detectedAtMs: Int64 = 0
    ) {
        self.branchRevId = branchRevId
        self.islandId = islandId
        self.baseRevId = baseRevId
        self.hlcTs = hlcTs
        self.deviceId = deviceId
        self.summary = summary
        self.status = status
        self.diagnosticJson = diagnosticJson
        self.detectedAtMs = detectedAtMs
    }
}

/// Key material derived by the Rust core (BIP39 / Base32 recovery code / pairing URI).
public struct SyncKeyBundle: Sendable, Equatable {
    public let masterKey: Data
    /// 12-word BIP39 mnemonic. `nil` when the key was imported from a Base32 code / pairing URI.
    public let mnemonic: String?
    /// `HLMK1-XXXXX-...` (71 chars).
    public let recoveryCode: String
    /// `holm://pair/v1?k=<base64url>`.
    public let pairingURI: String
    /// Hex of the 8-byte key fingerprint; safe to display.
    public let keyFingerprintHex: String

    public init(
        masterKey: Data,
        mnemonic: String?,
        recoveryCode: String,
        pairingURI: String,
        keyFingerprintHex: String
    ) {
        self.masterKey = masterKey
        self.mnemonic = mnemonic
        self.recoveryCode = recoveryCode
        self.pairingURI = pairingURI
        self.keyFingerprintHex = keyFingerprintHex
    }
}

// MARK: - Engine protocols (orthogonal to `HolmEngineClient`; wired to UniFFI at Integrate)

/// Instance-level sync FFI surface of `HolmEngine` (see §3.1 of the design doc).
public protocol HolmSyncEngineClient: Sendable {
    func syncPreparePush(deviceId: String, masterKey: Data) async throws -> [EncryptedDeltaBlob]
    func syncPreparePushWithOptions(
        deviceId: String,
        masterKey: Data,
        includeGlobalPrefs: Bool
    ) async throws -> [EncryptedDeltaBlob]
    func syncRescanQuarantinedV2Once() async throws -> [String]
    func syncMarkPushed(opIds: [String], nowMs: Int64) async throws -> UInt64
    func syncIngestRemoteBlobs(
        blobs: [RemoteSyncBlobInput],
        masterKey: Data,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> SyncApplyReport
    func syncListDownloadedBlobs() async throws -> [String]
    func syncMarkBlobsDownloaded(_ records: [DownloadedBlobRecord], nowMs: Int64) async throws
    func syncListRevisionBranches(islandId: String) async throws -> [RevisionBranchInfo]
    func syncResolveRevisionBranch(branchRevId: String) async throws
    func syncPendingPushCount() async throws -> UInt64
    func syncHasPushedOplog() async throws -> Bool
    func syncSynthesizeFullOplogBaseline(nowMs: Int64) async throws -> UInt64
}

public extension HolmSyncEngineClient {
    func syncPreparePushWithOptions(
        deviceId: String,
        masterKey: Data,
        includeGlobalPrefs: Bool
    ) async throws -> [EncryptedDeltaBlob] {
        try await syncPreparePush(deviceId: deviceId, masterKey: masterKey)
    }

    func syncRescanQuarantinedV2Once() async throws -> [String] {
        []
    }
}

/// Top-level (engine-less) key helpers from the sync FFI: `sync_generate_identity`,
/// `sync_import_key_material`, `sync_describe_master_key`.
public protocol HolmSyncKeyService: Sendable {
    func generateIdentity() throws -> SyncKeyBundle
    /// Accepts a 12-word mnemonic, an `HLMK1-...` recovery code or a `holm://pair/v1?k=` URI.
    func importKeyMaterial(_ input: String) throws -> SyncKeyBundle
    func describeMasterKey(_ masterKey: Data) throws -> SyncKeyBundle
}

public enum SyncKeyError: Error, LocalizedError, Sendable, Equatable {
    case invalidInput(String)

    public var errorDescription: String? {
        switch self {
        case let .invalidInput(detail): "恢复码无效：\(detail)"
        }
    }
}
