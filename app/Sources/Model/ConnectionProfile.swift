import Foundation

/// Datos de una conexión guardada. La contraseña vive aparte, en Keychain.
struct ConnectionProfile: Codable, Identifiable, Equatable, Sendable {
    var id = UUID()
    var name = ""
    var project = ""
    var engine = DatabaseEngine.mysql
    var host = "localhost"
    var port = DatabaseEngine.mysql.defaultPort
    var username = ""
    var database = ""
    var usesTLS = false

    var isValid: Bool {
        !name.trimmed.isEmpty && !host.trimmed.isEmpty && port > 0
    }

    func coreConfig(password: String?) -> ConnectionConfig {
        ConnectionConfig(
            engine: engine.coreEngine,
            host: host.trimmed,
            port: port,
            username: username.trimmed.nilIfEmpty,
            password: password?.nilIfEmpty,
            database: database.trimmed.nilIfEmpty,
            useTls: usesTLS
        )
    }
}

extension String {
    var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
    var nilIfEmpty: String? { isEmpty ? nil : self }
}
