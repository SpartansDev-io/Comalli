import Foundation
@testable import Comalli

final class FakeManager: ConnectionManagerProtocol {
    static let info = ServerInfo(version: "9.7", latencyMs: 1.5)
    let failure: ConnectionError?

    init(failure: ConnectionError? = nil) {
        self.failure = failure
    }

    func connect(id: String, config: ConnectionConfig) async throws -> ServerInfo {
        try respond()
    }

    func testConnection(config: ConnectionConfig) async throws -> ServerInfo {
        try respond()
    }

    func ping(id: String) async throws -> Double {
        try respond().latencyMs
    }

    func listTargets(id: String) async throws -> [String] {
        _ = try respond()
        return ["mysql", "tienda"]
    }

    /// Simula una tabla de tres páginas cuya única celda dice qué se pidió.
    func query(id: String, request: QueryRequest) async throws -> QueryPage {
        _ = try respond()
        let page = request.cursor.flatMap(Int.init) ?? 0
        return QueryPage(
            columns: ["eco"],
            rows: [["\(request.target ?? "-"):\(request.text):\(page)"]],
            nextCursor: page < 2 ? String(page + 1) : nil,
            affectedRows: nil
        )
    }

    func disconnect(id: String) async {}

    private func respond() throws -> ServerInfo {
        if let failure { throw failure }
        return Self.info
    }
}

actor MemoryProfileStore: ProfileStore {
    private(set) var profiles: [ConnectionProfile]
    private let loadFails: Bool

    init(_ profiles: [ConnectionProfile] = [], loadFails: Bool = false) {
        self.profiles = profiles
        self.loadFails = loadFails
    }

    func load() throws -> [ConnectionProfile] {
        if loadFails { throw CocoaError(.fileReadCorruptFile) }
        return profiles
    }

    func save(_ profiles: [ConnectionProfile]) {
        self.profiles = profiles
    }
}

actor MemoryCredentialStore: CredentialStore {
    private var passwords: [UUID: String] = [:]

    func password(for id: UUID) -> String? {
        passwords[id]
    }

    func setPassword(_ password: String?, for id: UUID) {
        passwords[id] = password
    }
}
