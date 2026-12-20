import Foundation
import Security

public enum CodeSigningMode: Sendable, Equatable {
    case stableTeamSigned(teamId: String)
    case adHocOrUnsigned
}

public protocol SigningStatusProvider: Sendable {
    func currentSigningMode() -> CodeSigningMode
}

public struct MacSecuritySigningStatusProvider: SigningStatusProvider, Sendable {
    public init() {}

    public func currentSigningMode() -> CodeSigningMode {
        #if os(macOS)
        var secCode: SecCode?
        guard SecCodeCopySelf([], &secCode) == errSecSuccess, let secCode else {
            return .adHocOrUnsigned
        }
        var staticCode: SecStaticCode?
        guard SecCodeCopyStaticCode(secCode, [], &staticCode) == errSecSuccess, let staticCode else {
            return .adHocOrUnsigned
        }
        var infoCF: CFDictionary?
        guard SecCodeCopySigningInformation(
            staticCode,
            SecCSFlags(rawValue: kSecCSSigningInformation),
            &infoCF
        ) == errSecSuccess,
        let info = infoCF as? [String: Any] else {
            return .adHocOrUnsigned
        }
        let flags = (info[kSecCodeInfoFlags as String] as? NSNumber)?.uint32Value ?? 0
        let teamId = info[kSecCodeInfoTeamIdentifier as String] as? String
        if (flags & SecCodeSignatureFlags.adhoc.rawValue) == 0,
           let teamId, !teamId.isEmpty {
            return .stableTeamSigned(teamId: teamId)
        }
        return .adHocOrUnsigned
        #else
        return .stableTeamSigned(teamId: "ios-sandbox")
        #endif
    }
}

/// Adaptive `SecretStore` routing `.stableTeamSigned` builds to `KeychainStore`
/// and `.adHocOrUnsigned` builds (e.g. local Xcode/SwiftPM ad-hoc builds) to `FileSecretStore`
/// with zero macOS Keychain authorization prompts.
public struct PlatformSecretStore: SecretStore, Sendable {
    public enum BackendKind: Sendable, Equatable {
        case keychain
        case file
    }

    public let signingMode: CodeSigningMode
    public let backendKind: BackendKind
    private let backingStore: any SecretStore

    public init(
        signingStatusProvider: any SigningStatusProvider = MacSecuritySigningStatusProvider(),
        keychainBackend: @autoclosure () -> any SecretStore = KeychainStore(),
        fileBackend: @autoclosure () -> any SecretStore = FileSecretStore()
    ) {
        let mode = signingStatusProvider.currentSigningMode()
        self.signingMode = mode
        switch mode {
        case .stableTeamSigned:
            self.backendKind = .keychain
            self.backingStore = keychainBackend()
        case .adHocOrUnsigned:
            self.backendKind = .file
            self.backingStore = fileBackend()
        }
    }

    public static func makeDefault() -> PlatformSecretStore {
        PlatformSecretStore()
    }

    public func saveSecret(_ value: String, for account: String) throws {
        try backingStore.saveSecret(value, for: account)
    }

    public func loadSecret(for account: String) throws -> String? {
        try backingStore.loadSecret(for: account)
    }

    public func deleteSecret(for account: String) throws {
        try backingStore.deleteSecret(for: account)
    }
}
