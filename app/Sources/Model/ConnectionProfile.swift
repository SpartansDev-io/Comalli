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
    var isProduction = false
    var isReadOnly = false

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
            useTls: usesTLS,
            readOnly: isReadOnly
        )
    }

    func matches(_ search: String) -> Bool {
        [name, project, host, engine.displayName].contains {
            $0.localizedCaseInsensitiveContains(search)
        }
    }
}

extension ConnectionProfile {
    /// Los archivos de la v0.1.0 no traen los campos de producción.
    init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decode(UUID.self, forKey: .id)
        name = try values.decode(String.self, forKey: .name)
        project = try values.decode(String.self, forKey: .project)
        engine = try values.decode(DatabaseEngine.self, forKey: .engine)
        host = try values.decode(String.self, forKey: .host)
        port = try values.decode(UInt16.self, forKey: .port)
        username = try values.decode(String.self, forKey: .username)
        database = try values.decode(String.self, forKey: .database)
        usesTLS = try values.decode(Bool.self, forKey: .usesTLS)
        isProduction = try values.decodeIfPresent(Bool.self, forKey: .isProduction) ?? false
        isReadOnly = try values.decodeIfPresent(Bool.self, forKey: .isReadOnly) ?? false
    }
}

extension String {
    var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
    var nilIfEmpty: String? { isEmpty ? nil : self }
}
