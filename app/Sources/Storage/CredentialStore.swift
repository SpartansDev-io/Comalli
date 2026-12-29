import Foundation

protocol CredentialStore: Sendable {
    func password(for id: UUID) async throws -> String?
    /// `nil` también si macOS tendría que pedir permiso para leerla.
    func passwordWithoutPrompt(for id: UUID) async -> String?
    /// Con `nil` borra la contraseña guardada.
    func setPassword(_ password: String?, for id: UUID) async throws
}
