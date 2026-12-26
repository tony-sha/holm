import Foundation
import Testing
@testable import HolmKit

/// Item106: recognized cross-island links are read from the current head IR via
/// `listIslandSchemaSummary`, mapped through the FFI bridge, and stay independent
/// of the device-local grant lifecycle.
@Suite("Item106 Cross-Island Link Engine Mapping")
struct Item106CrossIslandLinksTests {
    static let seedJson: String = #"""
    {
      "ir_version": "1.0",
      "meta": {
        "island_id": "item106_src",
        "name": "Item106 Source",
        "icon": "sparkles",
        "accent": "blue"
      },
      "schema": { "entities": {} },
      "queries": {
        "q_read_coffee": { "entity": "coffee", "source_island_id": "item106_dst" },
        "q_read_ledger": { "entity": "ledger", "source_island_id": "item106_dst" }
      },
      "views": {
        "home": { "id": "home_page", "type": "page", "title": "Home", "children": [] }
      },
      "actions": {
        "act_nav": { "steps": [
          { "op": "navigate_island", "target_island_id": "item106_dst" }
        ]},
        "act_write": { "steps": [
          { "op": "insert_cross_island_record", "target_island_id": "item106_dst", "entity": "coffee", "data": {} }
        ]},
        "act_dispatch": { "steps": [
          { "op": "dispatch_island_action", "target_island_id": "item106_dst", "action_id": "sync" }
        ]},
        "act_branch_nested": { "steps": [
          { "op": "branch", "when": "true",
            "then": [ { "op": "navigate_island", "target_island_id": "item106_dst" } ],
            "else_steps": [
              { "op": "insert_cross_island_record", "target_island_id": "item106_dst", "entity": "milk", "data": {} }
            ]
          }
        ]}
      }
    }
    """#

    @Test("schema summary maps all four link kinds with deduped subjects and counts")
    func mapsRecognizedLinks() async throws {
        let client = try LiveHolmEngineClient.inMemory()
        try await client.installSeedIfEmpty(seedJson: Self.seedJson)

        let brief = try await client.listIslandSchemaSummary(islandId: "item106_src")
        #expect(brief.islandId == "item106_src")

        let links = brief.crossIslandLinks
        #expect(links.count == 4)

        func link(_ kind: CrossIslandLinkKind) -> CrossIslandLinkRecord? {
            links.first { $0.kind == kind }
        }

        let read = try #require(link(.readQuery))
        #expect(read.sourceIslandId == "item106_src")
        #expect(read.targetIslandId == "item106_dst")
        #expect(read.targetSubjects == ["coffee", "ledger"])
        #expect(read.referenceCount == 2)
        #expect(read.requiresGrant == false)
        #expect(read.capability == nil)
        #expect(read.permissionKey == "none")
        #expect(read.id == "item106_src->item106_dst:read_query")

        let navigate = try #require(link(.navigate))
        #expect(navigate.targetSubjects.isEmpty)
        #expect(navigate.referenceCount == 2)
        #expect(navigate.requiresGrant == false)

        let write = try #require(link(.writeRecord))
        #expect(write.targetSubjects == ["coffee", "milk"])
        #expect(write.referenceCount == 2)
        #expect(write.requiresGrant == true)
        #expect(write.capability == .writeRecord)
        #expect(write.permissionKey == "write_record")

        let dispatch = try #require(link(.dispatchAction))
        #expect(dispatch.targetSubjects == ["sync"])
        #expect(dispatch.referenceCount == 1)
        #expect(dispatch.capability == .dispatchAction)

        // Output ordering: target, then fixed kind order.
        #expect(links.map(\.kind) == [.readQuery, .navigate, .writeRecord, .dispatchAction])
    }

    @Test("links are reported even with zero grants and grant lifecycle does not alter detection")
    func grantLifecycleDoesNotTouchLinks() async throws {
        let client = try LiveHolmEngineClient.inMemory()
        try await client.installSeedIfEmpty(seedJson: Self.seedJson)

        let before = try await client.listCrossIslandGrants(sourceIslandId: nil)
        #expect(before.isEmpty)

        // A write link exists but has no active grant yet.
        let brief0 = try await client.listIslandSchemaSummary(islandId: "item106_src")
        let write = try #require(brief0.crossIslandLinks.first { $0.kind == .writeRecord })
        #expect(write.referenceCount == 2)

        // Authorize the write capability.
        try await client.setCrossIslandGrant(
            sourceIslandId: "item106_src",
            targetIslandId: "item106_dst",
            capability: .writeRecord,
            enabled: true,
            note: "coffee"
        )
        let active = try await client.listCrossIslandGrants(sourceIslandId: "item106_src")
        #expect(active.count == 1)
        #expect(active[0].isActive == true)
        #expect(active[0].capability == .writeRecord)
        #expect(active[0].note == "coffee")

        // Read-only and navigate links never produce grant rows.
        let allGrants = try await client.listCrossIslandGrants(sourceIslandId: nil)
        #expect(allGrants.count == 1)

        // Revoke immediately.
        try await client.setCrossIslandGrant(
            sourceIslandId: "item106_src",
            targetIslandId: "item106_dst",
            capability: .writeRecord,
            enabled: false,
            note: "coffee"
        )
        let afterRevoke = try await client.listCrossIslandGrants(sourceIslandId: nil)
        #expect(afterRevoke.contains { $0.capability == .writeRecord && $0.isActive == false })

        // Detection is unchanged by grant state.
        let brief1 = try await client.listIslandSchemaSummary(islandId: "item106_src")
        #expect(brief1.crossIslandLinks.count == 4)
        #expect(brief1.crossIslandLinks.map(\.referenceCount).sorted() == [1, 2, 2, 2])
    }

    @Test("schema brief decodes older JSON without crossIslandLinks key")
    func legacyBriefDecodesWithEmptyLinks() throws {
        let json = """
        {"islandId":"old","name":"Old","entities":[],"actionIds":[],"viewIds":[]}
        """
        let brief = try JSONDecoder().decode(IslandSchemaBrief.self, from: Data(json.utf8))
        #expect(brief.crossIslandLinks.isEmpty)
    }
}
