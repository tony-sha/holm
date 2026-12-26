import Foundation
import Observation

public struct FormDraftKey: Hashable, Sendable {
    public let viewId: String
    public let formNodeId: String
    public let recordId: String?

    public init(viewId: String, formNodeId: String, recordId: String? = nil) {
        self.viewId = viewId
        self.formNodeId = formNodeId
        self.recordId = recordId
    }
}

/// Holds unsaved form input keyed by `(viewId, formNodeId, recordId?)`.
/// Guarantees that hot-reloads or periodic refreshes only backfill newly added fields'
/// defaults and never clobber the user's in-progress input.
@Observable
@MainActor
public final class FormDraftStore {
    public private(set) var drafts: [FormDraftKey: [String: HolmValue]] = [:]
    public private(set) var fieldErrors: [FormDraftKey: [String: String]] = [:]
    /// Keys whose draft was cleared by a successful submit. While sealed, *empty* writes
    /// (`.null` / blank `.text`) that controls emit during dismiss animations, focus loss or
    /// external-value reconciliation are dropped, so they can never resurrect a blank draft that
    /// would shadow `initialValues` on the next open of the same record. Any non-empty write
    /// (real user input) or a fresh `hydrateIfNeeded` unseals the key.
    public private(set) var sealedKeys: Set<FormDraftKey> = []

    public init() {}

    /// `true` for values that carry no user content (`.null`, blank text).
    public static func isEmptyValue(_ value: HolmValue) -> Bool {
        switch value {
        case .null:
            return true
        case let .text(text):
            return text.isEmpty
        default:
            return false
        }
    }

    public func isSealed(_ key: FormDraftKey) -> Bool {
        sealedKeys.contains(key)
    }

    /// Hydrates a form draft on first open, or backfills only missing keys on subsequent hot-reloads.
    public func hydrateIfNeeded(
        key: FormDraftKey,
        initialValues: [String: HolmValue],
        fieldDefaults: [String: HolmValue]
    ) {
        var combinedDefaults = fieldDefaults
        for (field, value) in initialValues {
            combinedDefaults[field] = value
        }

        // A (re)open always starts from the latest `initialValues`.
        sealedKeys.remove(key)

        if var existing = drafts[key] {
            var didChange = false
            for (field, defaultValue) in combinedDefaults where existing[field] == nil {
                existing[field] = defaultValue
                didChange = true
            }
            if didChange {
                drafts[key] = existing
            }
        } else {
            drafts[key] = combinedDefaults
        }
    }

    public func draft(for key: FormDraftKey) -> [String: HolmValue] {
        drafts[key] ?? [:]
    }

    public func value(for key: FormDraftKey, field: String) -> HolmValue? {
        drafts[key]?[field]
    }

    /// Backfills a control default only when `field` has no value yet.
    /// Never overwrites user input and never clears existing field errors.
    public func setDefaultIfMissing(_ value: HolmValue, for key: FormDraftKey, field: String) {
        if sealedKeys.contains(key), Self.isEmptyValue(value) { return }
        var current = drafts[key] ?? [:]
        guard current[field] == nil else { return }
        current[field] = value
        drafts[key] = current
    }

    public func setValue(_ value: HolmValue, for key: FormDraftKey, field: String, nodeId: String? = nil) {
        if sealedKeys.contains(key) {
            // Post-submit: ignore blank write-backs from controls reacting to the cleared draft.
            if Self.isEmptyValue(value) { return }
            sealedKeys.remove(key)
        }
        var current = drafts[key] ?? [:]
        current[field] = value
        drafts[key] = current

        if var errors = fieldErrors[key] {
            var removed = errors.removeValue(forKey: field) != nil
            if let nodeId, errors.removeValue(forKey: nodeId) != nil {
                removed = true
            }
            if removed {
                fieldErrors[key] = errors
            }
        }
    }

    public func setFieldErrors(_ errors: [FieldError], for key: FormDraftKey) {
        var map: [String: String] = [:]
        for error in errors {
            map[error.field] = error.message
        }
        fieldErrors[key] = map
    }

    public func errorMessage(for key: FormDraftKey, field: String) -> String? {
        fieldErrors[key]?[field]
    }

    public func clearErrors(for key: FormDraftKey) {
        fieldErrors[key] = nil
    }

    /// Clears the draft after a successful submit (or explicit discard) and seals the key so that
    /// late blank write-backs cannot repopulate it. See `sealedKeys`.
    public func clearDraft(for key: FormDraftKey) {
        drafts[key] = nil
        fieldErrors[key] = nil
        sealedKeys.insert(key)
    }
}
