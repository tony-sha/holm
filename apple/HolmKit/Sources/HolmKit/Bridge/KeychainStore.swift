import Foundation
import Security

public enum KeychainError: Error, LocalizedError, Sendable, Equatable {
    case unhandledStatus(OSStatus)
    case encodingFailed

    public var errorDescription: String? {
        switch self {
        case let .unhandledStatus(status):
            if status == errSecMissingEntitlement {
                return "Keychain 缺少访问权限 (-34018)：请确认未启用受限 App Sandbox 或已配置 Keychain 访问权限"
            }
            if let message = SecCopyErrorMessageString(status, nil) as String? {
                return "Keychain 错误：\(message) (\(status))"
            }
            return "Keychain 错误：状态码 \(status)"
        case .encodingFailed:
            return "无法编码密钥数据"
        }
    }
}

public protocol SecretStore: Sendable {
    func saveSecret(_ value: String, for account: String) throws
    func loadSecret(for account: String) throws -> String?
    func deleteSecret(for account: String) throws
}

/// Apple Keychain wrapper storing BYOK LLM API keys via Security framework.
public struct KeychainStore: SecretStore, Sendable {
    public let service: String

    public init(service: String = "app.holm.byok") {
        self.service = service
    }

    public func saveSecret(_ value: String, for account: String) throws {
        guard let data = value.data(using: .utf8) else {
            throw KeychainError.encodingFailed
        }

        let baseQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]

        let attributesToUpdate: [String: Any] = [
            kSecValueData as String: data,
        ]

        let updateStatus = SecItemUpdate(baseQuery as CFDictionary, attributesToUpdate as CFDictionary)
        if updateStatus == errSecSuccess {
            return
        }

        if updateStatus == errSecItemNotFound {
            var addQuery = baseQuery
            addQuery[kSecValueData as String] = data
            addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
            let addStatus = SecItemAdd(addQuery as CFDictionary, nil)
            guard addStatus == errSecSuccess else {
                throw KeychainError.unhandledStatus(addStatus)
            }
            return
        }

        throw KeychainError.unhandledStatus(updateStatus)
    }

    public func loadSecret(for account: String) throws -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]

        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound {
            return nil
        }
        guard status == errSecSuccess else {
            throw KeychainError.unhandledStatus(status)
        }
        guard let data = result as? Data, let str = String(data: data, encoding: .utf8) else {
            return nil
        }
        return str
    }

    public func deleteSecret(for account: String) throws {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        let status = SecItemDelete(query as CFDictionary)
        if status == errSecItemNotFound || status == errSecSuccess {
            return
        }
        throw KeychainError.unhandledStatus(status)
    }
}
