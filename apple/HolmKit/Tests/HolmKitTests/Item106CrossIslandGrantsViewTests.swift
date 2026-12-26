import Foundation
import Testing
@testable import HolmKit

/// Item106: pure decision logic for the cross-island grants management view.
/// The hosted SwiftUI tree is not used here (headless NSHostingView exposes an
/// empty AX tree), so state/action decisions are asserted directly.
@Suite("Item106 Cross-Island Grants View Decisions")
@MainActor
struct Item106CrossIslandGrantsViewTests {
    let source = "src_island"
    let target = "dst_island"

    func link(_ kind: CrossIslandLinkKind, subjects: [String] = [], count: Int = 1) -> CrossIslandLinkRecord {
        CrossIslandLinkRecord(
            sourceIslandId: source,
            targetIslandId: target,
            kind: kind,
            targetSubjects: subjects,
            referenceCount: count
        )
    }

    func grant(capability: CrossIslandCapability, active: Bool, note: String? = nil) -> CrossIslandGrantRecord {
        CrossIslandGrantRecord(
            sourceIslandId: source,
            targetIslandId: target,
            capability: capability,
            grantedAtMs: 1_700_000_000_000,
            revokedAtMs: active ? nil : 1_700_000_001_000,
            note: note
        )
    }

    func makeView(
        links: [CrossIslandLinkRecord] = [],
        grants: [CrossIslandGrantRecord] = [],
        filter: String? = nil,
        loadError: String? = nil
    ) -> CrossIslandGrantsView {
        CrossIslandGrantsView(
            grants: grants,
            filterSourceIslandId: filter,
            onToggleGrant: { _, _ in },
            links: links,
            loadError: loadError
        )
    }

    @Test("read-only query and navigation never require authorization or show actions")
    func readOnlyLinksNeedNoGrant() {
        for kind in [CrossIslandLinkKind.readQuery, .navigate] {
            let view = makeView(links: [link(kind)])
            #expect(view.authorizationState(for: link(kind)) == .notRequired)
            #expect(view.rowAction(for: link(kind)) == .none)
            #expect(view.authorizationNote(for: link(kind)) == nil)
        }
    }

    @Test("write link with no grant is missing and offers authorize")
    func writeLinkMissingOffersAuthorize() {
        let write = link(.writeRecord, subjects: ["coffee", "milk"], count: 2)
        let view = makeView(links: [write])
        #expect(view.authorizationState(for: write) == .missing)
        #expect(view.rowAction(for: write) == .authorize)
        // Note falls back to first structural subject.
        #expect(view.authorizationNote(for: write) == "coffee")
    }

    @Test("active grant yields active state and revoke action")
    func activeGrantYieldsRevoke() {
        let write = link(.writeRecord, subjects: ["coffee"])
        let active = grant(capability: .writeRecord, active: true, note: "coffee")
        let view = makeView(links: [write], grants: [active])

        let state = view.authorizationState(for: write)
        guard case let .active(g) = state else {
            Issue.record("expected active state, got \(state)")
            return
        }
        #expect(g.id == active.id)
        #expect(view.rowAction(for: write) == .revoke)
        #expect(view.authorizationNote(for: write) == "coffee")
    }

    @Test("revoked grant yields revoked state and reauthorize action")
    func revokedGrantYieldsReauthorize() {
        let dispatch = link(.dispatchAction, subjects: ["sync"])
        let revoked = grant(capability: .dispatchAction, active: false, note: "sync")
        let view = makeView(links: [dispatch], grants: [revoked])

        guard case .revoked = view.authorizationState(for: dispatch) else {
            Issue.record("expected revoked state")
            return
        }
        #expect(view.rowAction(for: dispatch) == .reauthorize)
        // Existing grant note wins over the subject fallback.
        #expect(view.authorizationNote(for: dispatch) == "sync")
    }

    @Test("blank grant note falls back to first subject")
    func blankNoteFallsBackToSubject() {
        let write = link(.writeRecord, subjects: ["ledger"])
        let blank = grant(capability: .writeRecord, active: true, note: "   ")
        let view = makeView(links: [write], grants: [blank])
        #expect(view.authorizationNote(for: write) == "ledger")
    }

    @Test("capability matching is scoped to source, target and capability")
    func grantMatchingIsScoped() {
        let write = link(.writeRecord)
        // Different capability must not match.
        let otherCap = grant(capability: .dispatchAction, active: true)
        // Different target must not match.
        let otherTarget = CrossIslandGrantRecord(
            sourceIslandId: source, targetIslandId: "other", capability: .writeRecord, grantedAtMs: 1
        )
        // Different source must not match.
        let otherSource = CrossIslandGrantRecord(
            sourceIslandId: "other_src", targetIslandId: target, capability: .writeRecord, grantedAtMs: 1
        )
        let view = makeView(links: [write], grants: [otherCap, otherTarget, otherSource])
        #expect(view.authorizationState(for: write) == .missing)
    }

    @Test("source filter applies to both links and grants")
    func filterAppliesToLinksAndGrants() {
        let aLink = link(.readQuery)
        let bLink = CrossIslandLinkRecord(
            sourceIslandId: "other_src", targetIslandId: target, kind: .readQuery
        )
        let aGrant = grant(capability: .writeRecord, active: true)
        let bGrant = CrossIslandGrantRecord(
            sourceIslandId: "other_src", targetIslandId: target,
            capability: .writeRecord, grantedAtMs: 1
        )
        let view = makeView(links: [aLink, bLink], grants: [aGrant, bGrant], filter: source)
        #expect(view.visibleLinks.count == 1)
        #expect(view.visibleLinks.first?.sourceIslandId == source)
        #expect(view.visibleGrants.count == 1)
        #expect(view.visibleGrants.first?.sourceIslandId == source)
    }

    @Test("empty state only when both lists are empty and there is no load error")
    func emptyStateConditions() {
        #expect(makeView().showsEmptyState == true)
        #expect(makeView(links: [link(.readQuery)]).showsEmptyState == false)
        #expect(makeView(grants: [grant(capability: .writeRecord, active: true)]).showsEmptyState == false)
        // A load error with empty cache must not masquerade as the empty state.
        #expect(makeView(loadError: "boom").showsEmptyState == false)
        // Filtered-out content still counts as content for the unfiltered view;
        // with a filter that matches nothing the filtered lists drive the state.
        let filtered = makeView(
            links: [CrossIslandLinkRecord(sourceIslandId: "x", targetIslandId: target, kind: .navigate)],
            filter: source
        )
        #expect(filtered.showsEmptyState == true)
    }

    @Test("legacy grants-only construction still works and is non-empty")
    func legacyGrantsOnlyBehavior() {
        let view = CrossIslandGrantsView(
            grants: [grant(capability: .dispatchAction, active: true)],
            islandNames: [source: "Src", target: "Dst"],
            filterSourceIslandId: source,
            onToggleGrant: { _, _ in }
        )
        #expect(view.links.isEmpty)
        #expect(view.visibleGrants.count == 1)
        #expect(view.showsEmptyState == false)
    }
}
