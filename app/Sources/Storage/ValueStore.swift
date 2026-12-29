import Foundation

protocol ValueStore<Value>: Sendable {
    associatedtype Value: Codable & Sendable
    /// Nada, si todavía no se ha guardado.
    func load() async throws -> Value?
    func save(_ value: Value) async throws
}

enum ValueStoreError: LocalizedError {
    case notLoaded

    var errorDescription: String? {
        "No se pudo leer el archivo guardado, así que no se escribirán cambios para no perderlo."
    }
}

/// Guarda un valor en un archivo JSON que solo puede leer el usuario.
actor JSONFileStore<Value: Codable & Sendable>: ValueStore {
    private let fileURL: URL

    init(fileURL: URL) {
        self.fileURL = fileURL
    }

    func load() throws -> Value? {
        guard FileManager.default.fileExists(atPath: fileURL.path) else { return nil }
        return try JSONDecoder().decode(Value.self, from: Data(contentsOf: fileURL))
    }

    func save(_ value: Value) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try FileManager.default.createDirectory(
            at: fileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try encoder.encode(value).write(to: fileURL, options: .atomic)
        try FileManager.default.setAttributes(
            [.posixPermissions: 0o600],
            ofItemAtPath: fileURL.path
        )
    }
}
