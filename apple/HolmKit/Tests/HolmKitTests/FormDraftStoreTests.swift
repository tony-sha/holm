import Foundation
import Testing
@testable import HolmKit

@Suite("FormDraftStore Tests")
struct FormDraftStoreTests {
    @Test("First open hydrates initialValues over fieldDefaults")
    @MainActor
    func testInitialHydration() {
        let store = FormDraftStore()
        let key = FormDraftKey(viewId: "edit_intake", formNodeId: "intake_form", recordId: "caf_1")

        store.hydrateIfNeeded(
            key: key,
            initialValues: ["drink": .text("手冲美式"), "mg": .int(150)],
            fieldDefaults: ["drink": .text(""), "mg": .int(100), "note": .text("")]
        )

        #expect(store.value(for: key, field: "drink") == .text("手冲美式"))
        #expect(store.value(for: key, field: "mg") == .int(150))
        #expect(store.value(for: key, field: "note") == .text(""))
    }

    @Test("Hot reload preserves unsaved user edits and backfills only new fields")
    @MainActor
    func testHotReloadPreservesDraftAndBackfillsNewDefaults() {
        let store = FormDraftStore()
        let key = FormDraftKey(viewId: "add_intake", formNodeId: "intake_form", recordId: nil)

        store.hydrateIfNeeded(
            key: key,
            initialValues: [:],
            fieldDefaults: ["drink": .text(""), "mg": .int(100)]
        )

        // User edits fields before hot reload arrives
        store.setValue(.text("燕麦拿铁"), for: key, field: "drink")
        store.setValue(.int(125), for: key, field: "mg")

        // Shaper commits a schema evolution adding `size` with default `"tall"` and changing `mg` default to 75
        store.hydrateIfNeeded(
            key: key,
            initialValues: [:],
            fieldDefaults: ["drink": .text("默认饮品"), "mg": .int(75), "size": .text("tall")]
        )

        #expect(store.value(for: key, field: "drink") == .text("燕麦拿铁"))
        #expect(store.value(for: key, field: "mg") == .int(125))
        #expect(store.value(for: key, field: "size") == .text("tall"))
    }

    @Test("Field errors attach to fields and clear when user edits the field")
    @MainActor
    func testFieldErrorsClearOnEdit() {
        let store = FormDraftStore()
        let key = FormDraftKey(viewId: "add_intake", formNodeId: "intake_form")

        store.setFieldErrors(
            [
                FieldError(field: "drink", message: "饮品名称不能为空"),
                FieldError(field: "mg", message: "咖啡因含量无效"),
            ],
            for: key
        )
        #expect(store.errorMessage(for: key, field: "drink") == "饮品名称不能为空")
        #expect(store.errorMessage(for: key, field: "mg") == "咖啡因含量无效")

        store.setValue(.text("冰美式"), for: key, field: "drink")
        #expect(store.errorMessage(for: key, field: "drink") == nil)
        #expect(store.errorMessage(for: key, field: "mg") == "咖啡因含量无效")
    }
}
