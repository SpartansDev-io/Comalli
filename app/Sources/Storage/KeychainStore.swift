import Foundation
import LocalAuthentication
import Security

struct KeychainError: LocalizedError {
    let status: OSStatus

    var errorDescription: String? {
        let reason = SecCopyErrorMessageString(status, nil) as String?
        return "Keychain: \(reason ?? "error \(status)")"
    }
}

/// Es un actor porque las llamadas a Keychain bloquean, incluso mientras macOS
/// pide permiso al usuario.
actor KeychainStore: CredentialStore {
    private let service: String

    init(service: String = "io.spartansdev.comalli") {
        self.service = service
    }

    func password(for id: UUID) throws -> String? {
        try read(baseQuery(for: id))
    }

    func passwordWithoutPrompt(for id: UUID) -> String? {
        let context = LAContext()
        context.interactionNotAllowed = true
        var query = baseQuery(for: id)
        query[kSecUseAuthenticationContext] = context
        return try? read(query)
    }

    private func read(_ baseQuery: [CFString: Any]) throws -> String? {
        var query = baseQuery
        query[kSecReturnData] = true
        query[kSecMatchLimit] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        guard status != errSecItemNotFound else { return nil }
        try check(status)
        return (result as? Data).flatMap { String(bytes: $0, encoding: .utf8) }
    }

    func setPassword(_ password: String?, for id: UUID) throws {
        guard let password else { return try delete(id) }
        let data = [kSecValueData: Data(password.utf8)]
        let query = baseQuery(for: id)
        let status = SecItemUpdate(query as CFDictionary, data as CFDictionary)
        if status == errSecItemNotFound {
            let item = query.merging(data) { _, new in new }
            try check(SecItemAdd(item as CFDictionary, nil))
        } else {
            try check(status)
        }
    }

    private func delete(_ id: UUID) throws {
        let status = SecItemDelete(baseQuery(for: id) as CFDictionary)
        guard status != errSecItemNotFound else { return }
        try check(status)
    }

    private func baseQuery(for id: UUID) -> [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: service,
            kSecAttrAccount: id.uuidString
        ]
    }

    private func check(_ status: OSStatus) throws {
        guard status == errSecSuccess else { throw KeychainError(status: status) }
    }
}
