import Foundation

protocol CredentialStore: Sendable {
    func password(for id: UUID) async throws -> String?
    /// Con `nil` borra la contraseña guardada.
    func setPassword(_ password: String?, for id: UUID) async throws
}
