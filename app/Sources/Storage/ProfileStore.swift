import Foundation

protocol ProfileStore: Sendable {
    func load() async throws -> [ConnectionProfile]
    func save(_ profiles: [ConnectionProfile]) async throws
}

enum ProfileStoreError: LocalizedError {
    case notLoaded

    var errorDescription: String? {
        "No se pudo leer el archivo de conexiones, así que no se guardarán cambios para no perderlo."
    }
}

actor JSONProfileStore: ProfileStore {
    static var defaultFileURL: URL {
        .applicationSupportDirectory.appending(path: "Comalli/connections.json")
    }

    private let fileURL: URL

    init(fileURL: URL) {
        self.fileURL = fileURL
    }

    func load() throws -> [ConnectionProfile] {
        guard FileManager.default.fileExists(atPath: fileURL.path) else { return [] }
        return try JSONDecoder().decode([ConnectionProfile].self, from: Data(contentsOf: fileURL))
    }

    func save(_ profiles: [ConnectionProfile]) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try FileManager.default.createDirectory(
            at: fileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try encoder.encode(profiles).write(to: fileURL, options: .atomic)
    }
}
