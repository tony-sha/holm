import Foundation
import Testing
import UniformTypeIdentifiers
@testable import HolmKit

@Suite("Sync settings file selection")
struct SyncFileImportTests {
    @Test("Dismissal preserves result routing; cancellation and subsequent requests reset the type")
    func dismissalAndReopening() {
        var selection = SyncFileImportState()
        #expect(!selection.isPresented)

        selection.present(.folder)
        #expect(selection.isPresented)
        #expect(selection.kind.contentTypes == [.folder])
        // A second action must not redirect the result of an already open folder picker.
        selection.present(.qrImage)
        #expect(selection.kind == .folder)

        // SwiftUI resets the presentation binding for both selection and cancellation.
        selection.isPresented = false
        #expect(selection.kind == .folder)
        selection.present(.folder)
        #expect(selection.isPresented)
        selection.isPresented = false
        selection.present(.qrImage)
        #expect(selection.kind.contentTypes == [.image])
        selection.isPresented = false
        #expect(selection.kind == .qrImage)
        selection.present(.qrImage)
        #expect(selection.isPresented)
        selection.isPresented = false
        selection.present(.folder)
        #expect(selection.kind.contentTypes == [.folder])
    }

    @Test("A picked local directory survives config persistence and a fresh bookmark resolver")
    func pickedFolderRestoresAccess() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let folder = root.appendingPathComponent("共享目录 with spaces", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let bookmark = try SystemBookmarkResolver.bookmarkForPickedFolder(folder)
        let storeURL = root.appendingPathComponent("sync-config.json")
        let config = SyncBackendConfig.folder(FolderSyncConfig(bookmark: bookmark, displayName: folder.lastPathComponent))
        try FileSyncConfigStore(fileURL: storeURL).save(config)
        let restored = try #require(try FileSyncConfigStore(fileURL: storeURL).load())
        #expect(restored == config)
        guard case let .folder(saved) = restored else {
            Issue.record("Expected folder configuration")
            return
        }

        let resolved = try SystemBookmarkResolver().resolve(saved.bookmark)
        #expect(resolved.url.standardizedFileURL == folder.standardizedFileURL)
        let transport = FolderSyncTransport(location: BookmarkFolderLocation(bookmark: saved.bookmark))
        defer { transport.stopObserving() }
        try transport.startObserving(onChange: {})
        try await transport.prepare()
        let data = Data("synthetic local folder selection".utf8)
        #expect(try await transport.upload(name: "0001-picker_test.holmblob", data: data) == .created)
        #expect(try await transport.download(name: "0001-picker_test.holmblob") == data)
        #expect(try await transport.listBlobs().blobs.map(\.name) == ["0001-picker_test.holmblob"])
    }

    @Test("Invalid selections and revoked folders fail without replacing a saved configuration")
    func invalidSelectionsPreserveConfiguration() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let folder = root.appendingPathComponent("Shared", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let bookmark = try SystemBookmarkResolver.bookmarkForPickedFolder(folder)
        let config = SyncBackendConfig.folder(FolderSyncConfig(bookmark: bookmark, displayName: "Shared"))
        let store = FileSyncConfigStore(fileURL: root.appendingPathComponent("config.json"))
        try store.save(config)
        let file = root.appendingPathComponent("regular-file.txt")
        try Data("synthetic".utf8).write(to: file)

        #expect(throws: SyncTransportError.folderUnavailable("请选择有效的文件夹")) {
            _ = try SystemBookmarkResolver.bookmarkForPickedFolder(file)
        }
        #expect(throws: (any Error).self) {
            _ = try SystemBookmarkResolver.bookmarkForPickedFolder(root.appendingPathComponent("missing"))
        }
        #expect(throws: SyncTransportError.folderUnavailable("请选择有效的文件夹")) {
            _ = try SystemBookmarkResolver.bookmarkForPickedFolder(URL(string: "https://example.invalid/folder")!)
        }
        #expect(try store.load() == config)

        try FileManager.default.removeItem(at: folder)
        for data in [bookmark, Data([0, 1, 2])] {
            do {
                _ = try BookmarkFolderLocation(bookmark: data).beginAccess()
                Issue.record("Expected a bookmark reauthorization error")
            } catch let error as SyncTransportError {
                guard case .bookmarkInvalid = error else {
                    Issue.record("Expected bookmarkInvalid, got \(error)")
                    continue
                }
            }
        }
        #expect(try store.load() == config)
    }
}
