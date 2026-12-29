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

    func describe(id: String, target: String?) async throws -> [TableInfo] {
        _ = try respond()
        return [.orders]
    }

    func cancelQuery(queryId: String) {}

    func disconnect(id: String) async {}

    private func respond() throws -> ServerInfo {
        if let failure { throw failure }
        return Self.info
    }
}

extension TableInfo {
    static let orders = TableInfo(
        name: "pedidos",
        columns: ["id", "cliente", "total"].map {
            ColumnInfo(name: $0, dataType: "int", isPrimaryKey: $0 == "id", isNullable: false)
        }
    )
}

actor MemoryStore<Value: Codable & Sendable>: ValueStore {
    private(set) var value: Value?
    private let loadFails: Bool

    init(_ value: Value? = nil, loadFails: Bool = false) {
        self.value = value
        self.loadFails = loadFails
    }

    func load() throws -> Value? {
        if loadFails { throw CocoaError(.fileReadCorruptFile) }
        return value
    }

    func save(_ value: Value) {
        self.value = value
    }
}

typealias MemoryProfileStore = MemoryStore<[ConnectionProfile]>

extension ConnectionLibrary {
    static func fake(
        profiles: MemoryProfileStore,
        failure: ConnectionError? = nil,
        idleClosures: AsyncStream<String> = AsyncStream { $0.finish() },
        credentials: MemoryCredentialStore = MemoryCredentialStore(),
        tabs: MemoryStore<WorkspaceRegistry.Saved> = MemoryStore(),
        history: MemoryStore<[HistoryEntry]> = MemoryStore()
    ) -> ConnectionLibrary {
        ConnectionLibrary(
            manager: FakeManager(failure: failure),
            idleClosures: idleClosures,
            profileStore: profiles,
            credentialStore: credentials,
            workspaces: WorkspaceRegistry(store: tabs),
            history: QueryHistory(store: history)
        )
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
