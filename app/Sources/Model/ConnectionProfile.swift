import Foundation

/// Servidor intermedio. Se autentica con el agente SSH o una clave sin frase.
struct SSHSettings: Codable, Equatable, Sendable {
    var isEnabled = false
    var host = ""
    /// Sin valor, decide `~/.ssh/config`.
    var port: UInt16?
    var username = ""
    var keyPath = ""

    var coreTunnel: SshTunnel? {
        guard isEnabled else { return nil }
        return SshTunnel(
            host: host.trimmed,
            port: port,
            username: username.trimmed.nilIfEmpty,
            keyPath: keyPath.nilIfEmpty
        )
    }
}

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
    /// Autoridad propia, en formato PEM.
    var caPath = ""
    var ssh = SSHSettings()
    var isProduction = false
    var isReadOnly = false

    var isValid: Bool {
        !name.trimmed.isEmpty && !host.trimmed.isEmpty && port > 0
            && (!ssh.isEnabled || !ssh.host.trimmed.isEmpty)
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
            caPath: caPath.nilIfEmpty,
            ssh: ssh.coreTunnel,
            readOnly: isReadOnly
        )
    }

    /// Una URI de MongoDB lleva la contraseña: nunca debe quedarse en `host`.
    static func isMongoURI(_ text: String) -> Bool {
        let scheme = text.trimmed.lowercased()
        return scheme.hasPrefix("mongodb://") || scheme.hasPrefix("mongodb+srv://")
    }

    /// Conserva lo que una URI no dice: nombre, proyecto, túnel y protecciones.
    mutating func useServer(of config: ConnectionConfig) {
        engine = .mongodb
        host = config.host
        port = config.port
        username = config.username ?? ""
        database = config.database ?? ""
        usesTLS = config.useTls
        caPath = config.caPath ?? ""
    }

    func matches(_ search: String) -> Bool {
        [name, project, host, engine.displayName].contains {
            $0.localizedCaseInsensitiveContains(search)
        }
    }
}

extension ConnectionProfile {
    /// Los archivos de versiones anteriores no traen todos los campos.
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
        caPath = try values.decodeIfPresent(String.self, forKey: .caPath) ?? ""
        ssh = try values.decodeIfPresent(SSHSettings.self, forKey: .ssh) ?? SSHSettings()
    }
}

extension String {
    var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
    var nilIfEmpty: String? { isEmpty ? nil : self }
}
