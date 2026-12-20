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

    @Test("Untouched Enum/Date/Toggle controls backfill defaults without clobbering edits or optional text")
    @MainActor
    func testUntouchedControlDefaultsBackfillWithoutOverwriting() {
        let store = FormDraftStore()
        let key = FormDraftKey(viewId: "add_item", formNodeId: "item_form")
        let fixedNow = Date(timeIntervalSince1970: 1_700_000_000)

        let enumProps = FieldInputProps(
            field: "category",
            label: "分类",
            fieldType: .enumOptions([
                EnumOption(value: "food", label: "餐饮"),
                EnumOption(value: "transit", label: "交通"),
            ]),
            required: true
        )
        let dateProps = FieldInputProps(
            field: "occurred_at",
            label: "日期",
            fieldType: .date,
            required: true
        )
        let toggleProps = FieldInputProps(
            field: "is_fixed",
            label: "固定支出",
            fieldType: .toggle,
            required: false
        )
        let optionalTextProps = FieldInputProps(
            field: "note",
            label: "备注",
            fieldType: .text,
            required: false
        )
        let numberProps = FieldInputProps(
            field: "amount",
            label: "金额",
            fieldType: .number,
            required: true
        )

        #expect(HolmFormView.defaultControlValue(for: enumProps, now: fixedNow) == .text("food"))
        #expect(HolmFormView.defaultControlValue(for: dateProps, now: fixedNow) == .timestampMs(1_700_000_000_000))
        #expect(HolmFormView.defaultControlValue(for: toggleProps, now: fixedNow) == .bool(false))
        #expect(HolmFormView.defaultControlValue(for: optionalTextProps, now: fixedNow) == nil)
        #expect(HolmFormView.defaultControlValue(for: numberProps, now: fixedNow) == nil)

        // Pre-seed user choice for category and attach a _form error; backfill must preserve both.
        store.setValue(.text("transit"), for: key, field: "category")
        store.setFieldErrors([FieldError(field: "_form", message: "保存失败")], for: key)

        let children = [
            FlatResolvedNode(irNodeId: "in_cat", renderId: "in_cat", kind: .fieldInput(enumProps)),
            FlatResolvedNode(irNodeId: "in_date", renderId: "in_date", kind: .fieldInput(dateProps)),
            FlatResolvedNode(irNodeId: "in_toggle", renderId: "in_toggle", kind: .fieldInput(toggleProps)),
            FlatResolvedNode(irNodeId: "in_note", renderId: "in_note", kind: .fieldInput(optionalTextProps)),
            FlatResolvedNode(irNodeId: "in_amount", renderId: "in_amount", kind: .fieldInput(numberProps)),
        ]
        HolmFormView.backfillUntouchedControlDefaults(
            children: children,
            formKey: key,
            draftStore: store,
            now: fixedNow
        )

        #expect(store.value(for: key, field: "category") == .text("transit"))
        #expect(store.value(for: key, field: "occurred_at") == .timestampMs(1_700_000_000_000))
        #expect(store.value(for: key, field: "is_fixed") == .bool(false))
        #expect(store.value(for: key, field: "note") == nil)
        #expect(store.value(for: key, field: "amount") == nil)
        #expect(store.errorMessage(for: key, field: "_form") == "保存失败")
    }

    @Test("Edit form hydration preserves initialValues and non-first fieldDefaults before backfill")
    @MainActor
    func testEditFormHydrationOrderPreservesInitialAndNonFirstDefaults() throws {
        let store = FormDraftStore()
        let key = FormDraftKey(viewId: "edit_item", formNodeId: "item_form", recordId: "rec_7")
        let fixedNow = Date(timeIntervalSince1970: 1_700_000_000)

        let enumProps = FieldInputProps(
            field: "category",
            label: "分类",
            fieldType: .enumOptions([
                EnumOption(value: "food", label: "餐饮"),
                EnumOption(value: "transit", label: "交通"),
            ]),
            required: true
        )
        let dateProps = FieldInputProps(
            field: "occurred_at",
            label: "日期",
            fieldType: .date,
            required: true
        )
        let toggleProps = FieldInputProps(
            field: "is_fixed",
            label: "固定支出",
            fieldType: .toggle,
            required: false
        )
        let children = [
            FlatResolvedNode(irNodeId: "in_cat", renderId: "in_cat", kind: .fieldInput(enumProps)),
            FlatResolvedNode(irNodeId: "in_date", renderId: "in_date", kind: .fieldInput(dateProps)),
            FlatResolvedNode(irNodeId: "in_toggle", renderId: "in_toggle", kind: .fieldInput(toggleProps)),
        ]

        // Parent `HolmFormView.onAppear` runs `hydrateIfNeeded` before `backfillUntouchedControlDefaults`.
        store.hydrateIfNeeded(
            key: key,
            initialValues: [
                "occurred_at": .timestampMs(1_600_000_000_000),
                "is_fixed": .bool(true),
            ],
            fieldDefaults: [
                "category": .text("transit"), // non-first option
            ]
        )
        HolmFormView.backfillUntouchedControlDefaults(
            children: children,
            formKey: key,
            draftStore: store,
            now: fixedNow
        )

        #expect(store.value(for: key, field: "category") == .text("transit"))
        #expect(store.value(for: key, field: "occurred_at") == .timestampMs(1_600_000_000_000))
        #expect(store.value(for: key, field: "is_fixed") == .bool(true))

        // Verify HolmFieldInputView.onAppear never calls setDefaultIfMissing ahead of parent hydration.
        let testFile = URL(fileURLWithPath: #filePath)
        let primitivesPath = testFile
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("Sources/HolmKit/Primitives/InteractivePrimitives.swift")
        let source = try String(contentsOf: primitivesPath, encoding: .utf8)
        let fieldInputSection = try #require(source.components(separatedBy: "public struct HolmFieldInputView").dropFirst().first)
        let bodyBeforeSegmented = fieldInputSection.components(separatedBy: "public struct HolmErrorPlaceholderView").first ?? fieldInputSection
        #expect(!bodyBeforeSegmented.contains("setDefaultIfMissing"))
    }
}
