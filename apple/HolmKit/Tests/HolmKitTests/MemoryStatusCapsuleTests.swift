import AppKit
import SwiftUI
import XCTest

@testable import HolmKit

// Item 80: transparent memory-injection display in AgentTalkBarView.
//
// Coverage layers:
// 1. Exact user-facing copy for the capsule summary (zh-Hans + English, all states).
// 2. The real ShaperCoordinator <-> real Rust engine (in-memory SQLite) lifecycle that
//    powers the management drawer: list / enable-toggle / delete.
// 3. A real agent run through LiveHolmEngineClient + MockAgentTransport proving the
//    capsule's `lastInjectedCount` input (`AgentTalkController.lastInjectedMemories`)
//    is populated by the real session entry-context memory injection, and that turning
//    the request gate off suppresses injection.
// 4. AgentTalkBarView exposes the optional coordinator and defaults to nil so every
//    pre-existing call site keeps compiling/behaving.
//
// Bitmap evidence of the production MemoryStatusCapsule / MemoryManagementDrawer is
// written only when HOLM_WRITE_MEMORY_SHOTS=1 (see testGenerateMemoryShots).
@MainActor
final class MemoryStatusCapsuleTests: XCTestCase {

    // MARK: - 1. Exact summary copy

    func testFormatSummaryChineseCopy() {
        XCTAssertEqual(
            MemoryStatusCapsule.formatSummary(activeCount: 3, injectedCount: 0,
                                              injectEnabled: true, language: .zhHans),
            "记忆 · 3 条生效"
        )
        XCTAssertEqual(
            MemoryStatusCapsule.formatSummary(activeCount: 3, injectedCount: 2,
                                              injectEnabled: true, language: .zhHans),
            "本次参考了你的 2 条习惯"
        )
        // "Off for this run" wins over a stale injected count (toggle semantics).
        XCTAssertEqual(
            MemoryStatusCapsule.formatSummary(activeCount: 3, injectedCount: 2,
                                              injectEnabled: false, language: .zhHans),
            "记忆 · 本次已关闭"
        )
        XCTAssertEqual(
            MemoryStatusCapsule.formatSummary(activeCount: 0, injectedCount: 0,
                                              injectEnabled: true, language: .zhHans),
            "记忆 · 0 条生效"
        )
    }

    func testFormatSummaryEnglishCopy() {
        XCTAssertEqual(
            MemoryStatusCapsule.formatSummary(activeCount: 3, injectedCount: 0,
                                              injectEnabled: true, language: .en),
            "Memory · 3 active"
        )
        XCTAssertEqual(
            MemoryStatusCapsule.formatSummary(activeCount: 3, injectedCount: 2,
                                              injectEnabled: true, language: .en),
            "Using 2 of your habits"
        )
        XCTAssertEqual(
            MemoryStatusCapsule.formatSummary(activeCount: 3, injectedCount: 2,
                                              injectEnabled: false, language: .en),
            "Memory · Off for this run"
        )
    }

    // MARK: - 2. Coordinator lifecycle against the real in-memory Rust engine

    private struct StubLlm: LlmCompleting {
        func complete(system: String, user: String) async throws -> String { "{}" }
    }

    private func makeEngine() async throws -> (LiveHolmEngineClient, HolmEngineService, ShaperCoordinator) {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { 1_800_000_000_000 },
            tzOffsetProvider: { 8 * 3600 }
        )
        let service = HolmEngineService(client: client)
        let coordinator = ShaperCoordinator(engine: service, llmClient: StubLlm())
        return (client, service, coordinator)
    }

    func testCoordinatorMemoryToggleAndDeleteLifecycle() async throws {
        let (client, _, coordinator) = try await makeEngine()

        try await coordinator.upsertMemory(
            category: .styleLayout, keySlug: "warm_neutral_palette",
            content: "偏好暖中性色", enabled: true
        )
        try await coordinator.upsertMemory(
            category: .unitThreshold, keySlug: "coffee_over_2_cups",
            content: "每天咖啡超过两杯提醒", enabled: true
        )
        await coordinator.refreshMemories()

        XCTAssertEqual(coordinator.memories.count, 2)
        XCTAssertEqual(coordinator.memories.filter(\.enabled).count, 2)

        let target = try XCTUnwrap(coordinator.memories.first { $0.keySlug == "coffee_over_2_cups" })
        await coordinator.toggleMemoryEnabled(memoryId: target.memoryId, enabled: false)

        let stored = try await client.listShaperMemories(includeDisabled: true)
        let toggled = try XCTUnwrap(stored.first { $0.keySlug == "coffee_over_2_cups" })
        XCTAssertFalse(toggled.enabled, "the drawer enable switch must persist through the real engine")
        XCTAssertEqual(coordinator.memories.first { $0.memoryId == target.memoryId }?.enabled, false)

        await coordinator.deleteMemory(memoryId: target.memoryId)
        let afterDelete = try await client.listShaperMemories(includeDisabled: true)
        XCTAssertEqual(afterDelete.count, 1)
        XCTAssertFalse(afterDelete.contains { $0.memoryId == target.memoryId })
        XCTAssertEqual(coordinator.memories.count, 1)
    }

    // MARK: - 3. Real engine injection -> controller.lastInjectedMemories -> capsule copy

    private func makeTalkController(engine: LiveHolmEngineClient) -> AgentTalkController {
        let session = HolmAgentSession(engine: engine, transport: MockAgentTransport())
        return AgentTalkController(session: session, engine: engine)
    }

    private func waitUntilIdle(_ controller: AgentTalkController, timeout: TimeInterval = 8) async {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if !controller.isRunning { return }
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertFalse(controller.isRunning, "scripted run should finish")
    }

    func testRealRunInjectsHabitsAndCapsuleCopyReflectsCount() async throws {
        let (client, _, coordinator) = try await makeEngine()
        try await coordinator.upsertMemory(
            category: .favoriteInstruction, keySlug: "answer_in_chinese",
            content: "始终用中文回答", enabled: true
        )
        try await coordinator.upsertMemory(
            category: .styleLayout, keySlug: "compact_cards",
            content: "偏好紧凑卡片布局", enabled: true
        )

        let controller = makeTalkController(engine: client)
        controller.injectMemories = true
        controller.submit(islandId: nil, explicitPrompt: "帮我看看今天")
        await waitUntilIdle(controller)

        XCTAssertGreaterThanOrEqual(
            controller.lastInjectedMemories.count, 1,
            "real Rust session entry context should inject seeded enabled habits"
        )

        let activeCount = coordinator.memories.filter(\.enabled).count
        let summary = MemoryStatusCapsule.formatSummary(
            activeCount: activeCount,
            injectedCount: controller.lastInjectedMemories.count,
            injectEnabled: controller.injectMemories,
            language: .zhHans
        )
        XCTAssertEqual(summary, "本次参考了你的 \(controller.lastInjectedMemories.count) 条习惯")
        XCTAssertTrue(controller.lastInjectedMemories.allSatisfy { !$0.memoryId.isEmpty })

        // The English copy uses the same count the capsule receives from the controller.
        let english = MemoryStatusCapsule.formatSummary(
            activeCount: activeCount,
            injectedCount: controller.lastInjectedMemories.count,
            injectEnabled: true, language: .en
        )
        XCTAssertEqual(english, "Using \(controller.lastInjectedMemories.count) of your habits")
    }

    func testDisablingRequestGateSuppressesInjection() async throws {
        let (client, _, coordinator) = try await makeEngine()
        try await coordinator.upsertMemory(
            category: .favoriteInstruction, keySlug: "answer_in_chinese_2",
            content: "始终用中文回答", enabled: true
        )

        let controller = makeTalkController(engine: client)
        controller.injectMemories = false
        controller.submit(islandId: nil, explicitPrompt: "再问一次")
        await waitUntilIdle(controller)

        XCTAssertTrue(
            controller.lastInjectedMemories.isEmpty,
            "includeMemories=false must reach the Rust entry context and suppress refs"
        )
        let summary = MemoryStatusCapsule.formatSummary(
            activeCount: coordinator.memories.count,
            injectedCount: controller.lastInjectedMemories.count,
            injectEnabled: controller.injectMemories,
            language: .zhHans
        )
        XCTAssertEqual(summary, "记忆 · 本次已关闭")
    }

    // MARK: - 4. View API / default compatibility

    func testTalkBarExposesMemoryCoordinatorAndDefaultsToNil() async throws {
        let (client, _, coordinator) = try await makeEngine()
        let controller = makeTalkController(engine: client)

        let wired = AgentTalkBarView(
            controller: controller, islandId: nil, islandName: nil,
            memoryCoordinator: coordinator
        )
        XCTAssertTrue(wired.memoryCoordinator === coordinator)

        let defaults = AgentTalkBarView(
            controller: controller, islandId: "island_a", islandName: "记账"
        )
        XCTAssertNil(defaults.memoryCoordinator,
                     "existing call sites must keep compiling and hide the capsule by default")
    }

    // MARK: - 5. Bitmap evidence (opt-in)

    func testGenerateMemoryShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_MEMORY_SHOTS"] == "1" else {
            return
        }

        let directory = evidenceDirectory()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)

        let memories = [
            ShaperMemoryItem(memoryId: "m1", category: .favoriteInstruction,
                             keySlug: "zh_reply", content: "始终用中文回答，先给结论", enabled: true),
            ShaperMemoryItem(memoryId: "m2", category: .styleLayout,
                             keySlug: "warm_palette", content: "偏好暖中性色与紧凑卡片", enabled: true),
            ShaperMemoryItem(memoryId: "m3", category: .unitThreshold,
                             keySlug: "coffee_limit", content: "每天咖啡超过两杯时提醒", enabled: false),
        ]
        let injectedIDs: Set<String> = ["m1", "m2"]

        let zhCapsule = MemoryStatusCapsule(
            memories: memories,
            injectMemoriesForRequest: true,
            lastInjectedCount: 2,
            injectedMemoryIds: injectedIDs,
            language: .zhHans
        )
        writePNG(zhCapsule, name: "talkbar-memory-capsule-zh-injected.png",
                 width: 360, directory: directory)

        let enCapsule = MemoryStatusCapsule(
            memories: memories,
            injectMemoriesForRequest: true,
            lastInjectedCount: 2,
            injectedMemoryIds: injectedIDs,
            language: .en
        )
        writePNG(enCapsule, name: "talkbar-memory-capsule-en-injected.png",
                 width: 360, directory: directory)

        let offCapsule = MemoryStatusCapsule(
            memories: memories,
            injectMemoriesForRequest: false,
            lastInjectedCount: 0,
            language: .zhHans
        )
        writePNG(offCapsule, name: "talkbar-memory-capsule-zh-off.png",
                 width: 360, directory: directory)

        let drawer = MemoryManagementDrawer(
            memories: memories,
            injectMemoriesForRequest: true,
            injectedMemoryIds: injectedIDs,
            language: .zhHans,
            onToggleInjectForRequest: { _ in },
            onToggleMemoryEnabled: { _, _ in },
            onDeleteMemory: { _ in }
        )
        // The drawer's memory list is a ScrollView, which ImageRenderer collapses;
        // a real NSHostingView in an offscreen borderless window rasterizes it faithfully.
        writeHostingPNG(drawer, name: "talkbar-memory-drawer-zh.png",
                        width: 380, height: 560, directory: directory)

        print("MEMORY_SHOTS_WRITTEN to \(directory.path)")
    }

    // MARK: - Helpers

    private func evidenceDirectory() -> URL {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("Package.swift").path) {
                let repoRoot = dir.deletingLastPathComponent()
                return repoRoot.appendingPathComponent("evidence-v100/p1-apple/talkbar-memory/shots",
                                                       isDirectory: true)
            }
            dir = dir.deletingLastPathComponent()
        }
        return URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("evidence-v100/p1-apple/talkbar-memory/shots", isDirectory: true)
    }

    private func writePNG(_ view: some View, name: String, width: CGFloat,
                          height: CGFloat? = nil, directory: URL) {
        let content = view
            .frame(width: width, height: height, alignment: .topLeading)
            .padding(16)
            .background(Color(red: 0.955, green: 0.955, blue: 0.972))
            .environment(\.colorScheme, .light)
        let renderer = ImageRenderer(content: content)
        renderer.scale = 2
        guard let image = renderer.nsImage,
              let tiff = image.tiffRepresentation,
              let bitmap = NSBitmapImageRep(data: tiff),
              let png = bitmap.representation(using: .png, properties: [:]) else {
            XCTFail("failed to rasterize \(name)")
            return
        }
        let url = directory.appendingPathComponent(name)
        do {
            try png.write(to: url, options: .atomic)
            print("SHOT_WRITTEN \(url.path) (\(png.count) bytes)")
        } catch {
            XCTFail("failed writing \(name): \(error)")
        }
    }

    /// Real AppKit-hosted bitmap capture (needed for ScrollView / Toggle controls that
    /// ImageRenderer does not rasterize faithfully in a headless test host).
    private func writeHostingPNG(_ view: some View, name: String, width: CGFloat,
                                 height: CGFloat, directory: URL) {
        let root = view
            .frame(width: width, height: height, alignment: .topLeading)
            .background(Color(red: 0.955, green: 0.955, blue: 0.972))
            .environment(\.colorScheme, .light)
        let hosting = NSHostingView(rootView: root)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)

        let window = NSWindow(
            contentRect: hosting.frame,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.contentView = hosting
        window.orderFrontRegardless()
        hosting.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        hosting.layoutSubtreeIfNeeded()

        guard let representation = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) else {
            window.orderOut(nil)
            XCTFail("bitmapImageRepForCachingDisplay returned nil for \(name)")
            return
        }
        hosting.cacheDisplay(in: hosting.bounds, to: representation)
        window.orderOut(nil)

        guard let png = representation.representation(using: .png, properties: [:]) else {
            XCTFail("PNG encoding failed for \(name)")
            return
        }
        let url = directory.appendingPathComponent(name)
        do {
            try png.write(to: url, options: .atomic)
            print("SHOT_WRITTEN \(url.path) (\(png.count) bytes)")
        } catch {
            XCTFail("failed writing \(name): \(error)")
        }
    }
}
