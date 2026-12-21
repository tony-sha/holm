import Foundation
#if canImport(WidgetKit)
import WidgetKit
#endif

/// Pure Swift file IPC for `widget-snapshot.json` and `widget-pending-actions.jsonl`.
/// Silently no-ops when no App Group entitlement is configured (Personal Team / unsigned Simulator builds).
public enum WidgetSnapshotWriter {
    public static let appGroupInfoPlistKey = "HolmAppGroupIdentifier"
    public static let snapshotFileName = "widget-snapshot.json"
    public static let pendingActionsFileName = "widget-pending-actions.jsonl"

    /// Resolves the shared App Group container directory if explicitly configured via Info.plist.
    /// Returns `nil` safely when running without paid App Group entitlements.
    public static func sharedContainerURL(
        bundle: Bundle = .main,
        fileManager: FileManager = .default
    ) -> URL? {
        guard let rawId = bundle.object(forInfoDictionaryKey: appGroupInfoPlistKey) as? String else {
            return nil
        }
        let groupId = rawId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !groupId.isEmpty, !groupId.contains("$(") else {
            return nil
        }
        return fileManager.containerURL(forSecurityApplicationGroupIdentifier: groupId)
    }

    /// Writes `snapshot` atomically into `directory` (defaults to the configured App Group container).
    /// Returns `true` when written, `false` when no shared container is available.
    @discardableResult
    public static func writeSnapshot(
        _ snapshot: WidgetSnapshot,
        to directory: URL? = nil,
        fileManager: FileManager = .default,
        reloadTimelines: Bool = true
    ) -> Bool {
        guard let targetDir = directory ?? sharedContainerURL(fileManager: fileManager) else {
            return false
        }
        do {
            try fileManager.createDirectory(at: targetDir, withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.sortedKeys]
            let data = try snapshot.fittingByteBudget(encoder: encoder)
            guard data.count <= WidgetSnapshot.maxEncodedBytes else {
                return false
            }
            let fileURL = targetDir.appendingPathComponent(snapshotFileName)
            try data.write(to: fileURL, options: .atomic)
            if reloadTimelines {
                reloadTimelinesIfAvailable()
            }
            return true
        } catch {
            return false
        }
    }

    /// Reads the latest snapshot from `directory` (defaults to the configured App Group container).
    public static func readSnapshot(
        from directory: URL? = nil,
        fileManager: FileManager = .default
    ) -> WidgetSnapshot? {
        guard let targetDir = directory ?? sharedContainerURL(fileManager: fileManager) else {
            return nil
        }
        let fileURL = targetDir.appendingPathComponent(snapshotFileName)
        guard let data = try? Data(contentsOf: fileURL),
              data.count <= WidgetSnapshot.maxEncodedBytes else {
            return nil
        }
        return try? JSONDecoder().decode(WidgetSnapshot.self, from: data)
    }

    /// Appends an idempotent quick-log action to `widget-pending-actions.jsonl`.
    @discardableResult
    public static func enqueuePendingAction(
        _ action: PendingWidgetAction,
        in directory: URL? = nil,
        fileManager: FileManager = .default
    ) -> Bool {
        guard let targetDir = directory ?? sharedContainerURL(fileManager: fileManager) else {
            return false
        }
        do {
            try fileManager.createDirectory(at: targetDir, withIntermediateDirectories: true)
            let fileURL = targetDir.appendingPathComponent(pendingActionsFileName)
            var existing = loadPendingActions(from: fileURL)
            if existing.contains(where: { $0.opId == action.opId }) {
                return true
            }
            existing.append(action)
            // Keep queue bounded so extension storage stays tiny.
            let bounded = Array(existing.suffix(64))
            try writePendingActions(bounded, to: fileURL)
            return true
        } catch {
            return false
        }
    }

    /// Reads and clears all queued quick-log actions so the host app can replay them once.
    public static func drainPendingActions(
        from directory: URL? = nil,
        fileManager: FileManager = .default
    ) -> [PendingWidgetAction] {
        guard let targetDir = directory ?? sharedContainerURL(fileManager: fileManager) else {
            return []
        }
        let fileURL = targetDir.appendingPathComponent(pendingActionsFileName)
        let actions = loadPendingActions(from: fileURL)
        if fileManager.fileExists(atPath: fileURL.path) {
            try? fileManager.removeItem(at: fileURL)
        }
        return actions
    }

    /// Optimistically bumps `updatedAtMs` in the stored snapshot after a widget button press.
    @discardableResult
    public static func markSnapshotOptimisticallyUpdated(
        in directory: URL? = nil,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        fileManager: FileManager = .default
    ) -> Bool {
        guard let current = readSnapshot(from: directory, fileManager: fileManager) else {
            return false
        }
        let updated = WidgetSnapshot(
            schemaVersion: current.schemaVersion,
            updatedAtMs: nowMs,
            pinnedIsland: current.pinnedIsland,
            recentIslands: current.recentIslands
        )
        return writeSnapshot(updated, to: directory, fileManager: fileManager, reloadTimelines: true)
    }

    public static func reloadTimelinesIfAvailable() {
        #if canImport(WidgetKit)
        WidgetCenter.shared.reloadAllTimelines()
        #endif
    }

    private static func loadPendingActions(from fileURL: URL) -> [PendingWidgetAction] {
        guard let raw = try? String(contentsOf: fileURL, encoding: .utf8) else {
            return []
        }
        let decoder = JSONDecoder()
        return raw
            .split(whereSeparator: \.isNewline)
            .compactMap { line -> PendingWidgetAction? in
                guard let data = line.data(using: .utf8) else { return nil }
                return try? decoder.decode(PendingWidgetAction.self, from: data)
            }
    }

    private static func writePendingActions(_ actions: [PendingWidgetAction], to fileURL: URL) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let lines = try actions.map { action -> String in
            let data = try encoder.encode(action)
            return String(decoding: data, as: UTF8.self)
        }
        let payload = lines.joined(separator: "\n") + (lines.isEmpty ? "" : "\n")
        try Data(payload.utf8).write(to: fileURL, options: .atomic)
    }
}
