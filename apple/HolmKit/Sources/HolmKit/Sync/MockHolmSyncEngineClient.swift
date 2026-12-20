import CryptoKit
import Foundation
import Synchronization

// MARK: - Mock sync engine

/// In-memory `HolmSyncEngineClient` used by previews and the `Sync*Tests` suites.
/// Thread-safe (`Mutex`), records every call, tracks max concurrent in-flight calls
/// (used to prove the coordinator never overlaps engine calls) and supports failure injection.
public final class MockHolmSyncEngineClient: HolmSyncEngineClient, Sendable {
    public struct State: Sendable {
        public var pendingBlobs: [EncryptedDeltaBlob] = []
        public var pushedOpIds: [String] = []
        public var preparePushCalls: Int = 0
        public var ingestCalls: [[RemoteSyncBlobInput]] = []
        public var ingestMasterKeys: [Data] = []
        public var downloadedLedger: [String: DownloadedBlobRecord] = [:]
        public var markDownloadedCalls: [[DownloadedBlobRecord]] = []
        public var branches: [String: [RevisionBranchInfo]] = [:]
        public var resolvedBranchRevIds: [String] = []
        public var baselineCalls: Int = 0
        public var listBranchesCalls: [String] = []

        public var preparePushError: (any Error)?
        public var ingestError: (any Error)?
        public var markPushedError: (any Error)?

        /// Produces the report for an ingest call. Defaults to "applied N ops, no islands touched".
        public var reportProvider: @Sendable ([RemoteSyncBlobInput]) -> SyncApplyReport = { blobs in
            SyncApplyReport(appliedOpsCount: UInt64(blobs.count))
        }

        public var inFlight: Int = 0
        public var maxInFlight: Int = 0
        /// Artificial latency applied to every call (to widen race windows in concurrency tests).
        public var latency: Duration?
    }

    private let state = Mutex(State())

    public init() {}

    // MARK: Test configuration / inspection

    public func withState<R>(_ body: (inout State) -> R) -> R {
        state.withLock { body(&$0) }
    }

    public func enqueuePendingBlob(_ blob: EncryptedDeltaBlob) {
        state.withLock { $0.pendingBlobs.append(blob) }
    }

    public func setBranches(_ branches: [RevisionBranchInfo], islandId: String) {
        state.withLock { $0.branches[islandId] = branches }
    }

    public var snapshot: State { state.withLock { $0 } }

    // MARK: HolmSyncEngineClient

    public func syncPreparePush(deviceId: String, masterKey: Data) async throws -> [EncryptedDeltaBlob] {
        try await enter()
        defer { leave() }
        return try state.withLock { s in
            s.preparePushCalls += 1
            if let error = s.preparePushError { throw error }
            let pushed = Set(s.pushedOpIds)
            return s.pendingBlobs.filter { blob in !blob.opIds.allSatisfy(pushed.contains) }
        }
    }

    public func syncMarkPushed(opIds: [String], nowMs: Int64) async throws -> UInt64 {
        try await enter()
        defer { leave() }
        return try state.withLock { s in
            if let error = s.markPushedError { throw error }
            let fresh = opIds.filter { !s.pushedOpIds.contains($0) }
            s.pushedOpIds.append(contentsOf: fresh)
            return UInt64(fresh.count)
        }
    }

    public func syncIngestRemoteBlobs(
        blobs: [RemoteSyncBlobInput],
        masterKey: Data,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> SyncApplyReport {
        try await enter()
        defer { leave() }
        return try state.withLock { s in
            s.ingestCalls.append(blobs)
            s.ingestMasterKeys.append(masterKey)
            if let error = s.ingestError { throw error }
            return s.reportProvider(blobs)
        }
    }

    public func syncListDownloadedBlobs() async throws -> [String] {
        try await enter()
        defer { leave() }
        return state.withLock { Array($0.downloadedLedger.keys).sorted() }
    }

    public func syncMarkBlobsDownloaded(_ records: [DownloadedBlobRecord], nowMs: Int64) async throws {
        try await enter()
        defer { leave() }
        state.withLock { s in
            s.markDownloadedCalls.append(records)
            for record in records {
                s.downloadedLedger[record.blobName] = record
            }
        }
    }

    public func syncListRevisionBranches(islandId: String) async throws -> [RevisionBranchInfo] {
        try await enter()
        defer { leave() }
        return state.withLock { s in
            s.listBranchesCalls.append(islandId)
            return s.branches[islandId] ?? []
        }
    }

    public func syncResolveRevisionBranch(branchRevId: String) async throws {
        try await enter()
        defer { leave() }
        state.withLock { s in
            s.resolvedBranchRevIds.append(branchRevId)
            for (islandId, list) in s.branches {
                s.branches[islandId] = list.map { info in
                    guard info.branchRevId == branchRevId else { return info }
                    return RevisionBranchInfo(
                        branchRevId: info.branchRevId,
                        islandId: info.islandId,
                        baseRevId: info.baseRevId,
                        hlcTs: info.hlcTs,
                        deviceId: info.deviceId,
                        summary: info.summary,
                        status: .resolved,
                        diagnosticJson: info.diagnosticJson,
                        detectedAtMs: info.detectedAtMs
                    )
                }
            }
        }
    }

    public func syncPendingPushCount() async throws -> UInt64 {
        try await enter()
        defer { leave() }
        return state.withLock { s in
            let pushed = Set(s.pushedOpIds)
            let all = s.pendingBlobs.flatMap(\.opIds)
            return UInt64(all.filter { !pushed.contains($0) }.count)
        }
    }

    public func syncHasPushedOplog() async throws -> Bool {
        try await enter()
        defer { leave() }
        return state.withLock { !$0.pushedOpIds.isEmpty }
    }

    public func syncSynthesizeFullOplogBaseline(nowMs: Int64) async throws -> UInt64 {
        try await enter()
        defer { leave() }
        return state.withLock { s in
            s.baselineCalls += 1
            s.pushedOpIds.removeAll()
            s.downloadedLedger.removeAll()
            return UInt64(s.pendingBlobs.flatMap(\.opIds).count)
        }
    }

    // MARK: In-flight tracking

    private func enter() async throws {
        let latency = state.withLock { s -> Duration? in
            s.inFlight += 1
            s.maxInFlight = max(s.maxInFlight, s.inFlight)
            return s.latency
        }
        if let latency {
            do {
                try await Task.sleep(for: latency)
            } catch {
                leave()
                throw error
            }
        }
    }

    private func leave() {
        state.withLock { $0.inFlight -= 1 }
    }
}

// MARK: - Swift key codec (Base32 recovery code + pairing URI) shared by mock key service & UI validation

/// Pure-Swift implementation of the *frozen* recovery-code and pairing-URI formats (§2.2.1).
/// The Rust core stays authoritative; this codec lets the UI pre-validate input offline and
/// powers `MockSyncKeyService`.
public enum SyncKeyCodec {
    public static let recoveryPrefix = "HLMK1-"
    public static let pairingPrefix = "holm://pair/v1?k="
    private static let alphabet = Array("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")

    /// CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF, no reflection, xorout 0.
    public static func crc16CCITTFalse(_ data: Data) -> UInt16 {
        var crc: UInt16 = 0xFFFF
        for byte in data {
            crc ^= UInt16(byte) << 8
            for _ in 0..<8 {
                crc = (crc & 0x8000) != 0 ? (crc << 1) ^ 0x1021 : (crc << 1)
            }
        }
        return crc
    }

    public static func base32Encode(_ data: Data) -> String {
        var output = ""
        var buffer: UInt32 = 0
        var bits = 0
        for byte in data {
            buffer = (buffer << 8) | UInt32(byte)
            bits += 8
            while bits >= 5 {
                output.append(alphabet[Int((buffer >> UInt32(bits - 5)) & 0x1F)])
                bits -= 5
            }
        }
        if bits > 0 {
            output.append(alphabet[Int((buffer << UInt32(5 - bits)) & 0x1F)])
        }
        return output
    }

    public static func base32Decode(_ text: String) -> Data? {
        var buffer: UInt32 = 0
        var bits = 0
        var out = Data()
        for char in text {
            guard let idx = alphabet.firstIndex(of: char) else { return nil }
            buffer = (buffer << 5) | UInt32(idx)
            bits += 5
            if bits >= 8 {
                out.append(UInt8((buffer >> UInt32(bits - 8)) & 0xFF))
                bits -= 8
            }
        }
        if bits > 0 {
            let mask = (UInt32(1) << UInt32(bits)) - 1
            if (buffer & mask) != 0 { return nil }
        }
        return out
    }

    public static func recoveryCode(for masterKey: Data) -> String {
        var payload = masterKey
        let crc = crc16CCITTFalse(masterKey)
        payload.append(UInt8(crc >> 8))
        payload.append(UInt8(crc & 0xFF))
        let encoded = base32Encode(payload)
        let groups = stride(from: 0, to: encoded.count, by: 5).map { start -> String in
            let s = encoded.index(encoded.startIndex, offsetBy: start)
            let e = encoded.index(s, offsetBy: 5, limitedBy: encoded.endIndex) ?? encoded.endIndex
            return String(encoded[s..<e])
        }
        return recoveryPrefix + groups.joined(separator: "-")
    }

    /// Returns the 32-byte key, or `nil` on wrong prefix/length/charset/CRC.
    public static func masterKey(fromRecoveryCode code: String) -> Data? {
        let trimmed = code.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()
        guard trimmed.hasPrefix(recoveryPrefix) else { return nil }
        let body = trimmed.dropFirst(recoveryPrefix.count).replacingOccurrences(of: "-", with: "")
        guard body.count == 55, let payload = base32Decode(body), payload.count >= 34 else { return nil }
        let key = payload.prefix(32)
        let crc = (UInt16(payload[32]) << 8) | UInt16(payload[33])
        guard crc16CCITTFalse(Data(key)) == crc else { return nil }
        return Data(key)
    }

    public static func pairingURI(for masterKey: Data) -> String {
        pairingPrefix + base64URLNoPad(masterKey)
    }

    public static func masterKey(fromPairingURI uri: String) -> Data? {
        let trimmed = uri.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix(pairingPrefix) else { return nil }
        let value = String(trimmed.dropFirst(pairingPrefix.count))
        guard let data = base64URLDecode(value), data.count == 32 else { return nil }
        return data
    }

    public static func base64URLNoPad(_ data: Data) -> String {
        data.base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    public static func base64URLDecode(_ text: String) -> Data? {
        var s = text.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while s.count % 4 != 0 { s.append("=") }
        return Data(base64Encoded: s)
    }

    public static func fingerprintHex(for masterKey: Data) -> String {
        let key = SymmetricKey(data: masterKey)
        let mac = HMAC<SHA256>.authenticationCode(for: Data("holm:sync:v1:key-fingerprint".utf8), using: key)
        return Data(mac).prefix(8).map { String(format: "%02x", $0) }.joined()
    }
}

/// Deterministic-capable mock of the Rust key helpers (real Base32/CRC/URI, fake mnemonic).
public struct MockSyncKeyService: HolmSyncKeyService {
    private let fixedKey: Data?

    public init(fixedKey: Data? = nil) {
        self.fixedKey = fixedKey
    }

    public func generateIdentity() throws -> SyncKeyBundle {
        let key = fixedKey ?? Data((0..<32).map { _ in UInt8.random(in: 0...255) })
        return bundle(masterKey: key, mnemonic: Self.mockMnemonic(for: key))
    }

    public func importKeyMaterial(_ input: String) throws -> SyncKeyBundle {
        let trimmed = input.trimmingCharacters(in: .whitespacesAndNewlines)
        if let key = SyncKeyCodec.masterKey(fromPairingURI: trimmed) {
            return bundle(masterKey: key, mnemonic: nil)
        }
        if trimmed.uppercased().hasPrefix(SyncKeyCodec.recoveryPrefix) {
            guard let key = SyncKeyCodec.masterKey(fromRecoveryCode: trimmed) else {
                throw SyncKeyError.invalidInput("恢复码校验失败，请检查是否抄错字符")
            }
            return bundle(masterKey: key, mnemonic: nil)
        }
        let words = trimmed.split(whereSeparator: \.isWhitespace)
        if words.count == 12 {
            let key = Data(SHA256.hash(data: Data(("mock-mnemonic:" + words.joined(separator: " ")).utf8)))
            return bundle(masterKey: key, mnemonic: words.joined(separator: " "))
        }
        throw SyncKeyError.invalidInput("无法识别的格式")
    }

    public func describeMasterKey(_ masterKey: Data) throws -> SyncKeyBundle {
        guard masterKey.count == 32 else { throw SyncKeyError.invalidInput("MasterKey 必须为 32 字节") }
        return bundle(masterKey: masterKey, mnemonic: nil)
    }

    private func bundle(masterKey: Data, mnemonic: String?) -> SyncKeyBundle {
        SyncKeyBundle(
            masterKey: masterKey,
            mnemonic: mnemonic,
            recoveryCode: SyncKeyCodec.recoveryCode(for: masterKey),
            pairingURI: SyncKeyCodec.pairingURI(for: masterKey),
            keyFingerprintHex: SyncKeyCodec.fingerprintHex(for: masterKey)
        )
    }

    static func mockMnemonic(for key: Data) -> String {
        let words = ["alpha", "bravo", "cedar", "delta", "ember", "fjord", "gamma", "harbor", "island", "jungle", "kernel", "lumen"]
        return key.prefix(12).enumerated().map { words[Int($0.element) % words.count] }.joined(separator: " ")
    }
}
