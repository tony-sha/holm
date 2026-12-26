import Foundation
import Testing
@testable import HolmKit
@testable import HolmMacApp

/// Item106: App-level aggregation of recognized links across every island and
/// the atomic cache/error semantics of `refreshCrossIslandGrants()`.
@Suite("Item106 Cross-Island Grants App State")
@MainActor
struct Item106CrossIslandLinksAppTests {
    static let seedJson: String = #"""
    {
      "ir_version": "1.0",
      "meta": {
        "island_id": "item106_app_src",
        "name": "Item106 App Source",
        "icon": "sparkles",
        "accent": "blue"
      },
      "schema": { "entities": {} },
      "queries": {
        "q_read": { "entity": "coffee", "source_island_id": "item106_app_dst" }
      },
      "views": {
        "home": { "id": "home_page", "type": "page", "title": "Home", "children": [] }
      },
      "actions": {
        "act_write": { "steps": [
          { "op": "insert_cross_island_record", "target_island_id": "item106_app_dst", "entity": "coffee", "data": {} }
        ]},
        "act_nav": { "steps": [
          { "op": "navigate_island", "target_island_id": "item106_app_dst" }
        ]}
      }
    }
    """#

    func makeModel() async throws -> (HolmAppModel, LiveHolmEngineClient) {
        let engine = try LiveHolmEngineClient.inMemory()
        try await engine.installSeedIfEmpty(seedJson: Self.seedJson)
        let model = HolmAppModel(
            engineClient: engine,
            shaperLlmClient: SidebarTestLlmClient(responses: ["{}"])
        )
        await model.store.loadIslands()
        return (model, engine)
    }

    @Test("refresh aggregates links and keeps the UI out of the empty state")
    func refreshPopulatesLinks() async throws {
        let (model, _) = try await makeModel()

        await model.refreshCrossIslandGrants()

        #expect(model.crossIslandLoadError == nil)
        #expect(model.crossIslandGrants.isEmpty)
        #expect(model.crossIslandLinks.count == 3)
        #expect(model.crossIslandLinks.map(\.kind) == [.readQuery, .navigate, .writeRecord])

        let view = CrossIslandGrantsView(
            grants: model.crossIslandGrants,
            onToggleGrant: { _, _ in },
            links: model.crossIslandLinks,
            loadError: model.crossIslandLoadError
        )
        #expect(view.showsEmptyState == false)
        #expect(view.visibleLinks.count == 3)
    }

    @Test("set grant refreshes into active state; revoke refreshes into revoked state")
    func grantThenRevokeUpdatesPublishedState() async throws {
        let (model, _) = try await makeModel()
        await model.refreshCrossIslandGrants()

        let write = try #require(model.crossIslandLinks.first { $0.kind == .writeRecord })

        await model.setCrossIslandGrant(
            sourceIslandId: write.sourceIslandId,
            targetIslandId: write.targetIslandId,
            capability: .writeRecord,
            enabled: true,
            note: write.targetSubjects.first
        )
        let active = try #require(model.crossIslandGrants.first { $0.capability == .writeRecord })
        #expect(active.isActive == true)
        #expect(active.note == "coffee")
        #expect(model.crossIslandLoadError == nil)

        // The view derives the active state from the refreshed grant list.
        let activeView = CrossIslandGrantsView(
            grants: model.crossIslandGrants,
            onToggleGrant: { _, _ in },
            links: model.crossIslandLinks
        )
        #expect(activeView.rowAction(for: write) == .revoke)

        await model.setCrossIslandGrant(
            sourceIslandId: write.sourceIslandId,
            targetIslandId: write.targetIslandId,
            capability: .writeRecord,
            enabled: false,
            note: "coffee"
        )
        let revoked = try #require(model.crossIslandGrants.first { $0.capability == .writeRecord })
        #expect(revoked.isActive == false)
        #expect(model.crossIslandLinks.count == 3)

        let revokedView = CrossIslandGrantsView(
            grants: model.crossIslandGrants,
            onToggleGrant: { _, _ in },
            links: model.crossIslandLinks
        )
        #expect(revokedView.rowAction(for: write) == .reauthorize)
    }

    @Test("failed refresh keeps previous cache and exposes a readable error")
    func failureRetainsCachedLinksAndSetsError() async throws {
        let (model, engine) = try await makeModel()
        await model.refreshCrossIslandGrants()
        let cachedLinks = model.crossIslandLinks
        #expect(cachedLinks.count == 3)

        // Remove the island out from under the still-cached store island list;
        // the next schema summary read fails. Refresh must not clear the cache.
        try await engine.deleteIsland(islandId: "item106_app_src", nowMs: 1_700_000_000_000)
        await model.refreshCrossIslandGrants()

        #expect(model.crossIslandLoadError != nil)
        #expect(model.crossIslandLinks == cachedLinks)

        let errorView = CrossIslandGrantsView(
            grants: model.crossIslandGrants,
            onToggleGrant: { _, _ in },
            links: model.crossIslandLinks,
            loadError: model.crossIslandLoadError
        )
        // Error banner + cached rows, never the "no links" empty state.
        #expect(errorView.showsEmptyState == false)
        #expect(errorView.visibleLinks.count == 3)
    }
}
