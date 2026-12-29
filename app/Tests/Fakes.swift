import Foundation
@testable import Comalli

/// Servidor de mentira que recuerda lo ejecutado y si hay una transacción.
actor FakeServer {
    private(set) var executed: [String] = []
    private(set) var isInTransaction = false

    /// Imita al núcleo: devuelve si la ejecución abrió una transacción.
    func run(_ request: QueryRequest, changesRows: Bool) throws -> Bool {
        if request.transaction == .required && !isInTransaction {
            throw ConnectionError.TransactionLost
        }
        executed.append(request.text)
        let starts = request.transaction == .ensure && !isInTransaction && changesRows
        isInTransaction = isInTransaction || starts
        return starts
    }

    func expireTransaction() {
        isInTransaction = false
    }

    func endTransaction(commit: Bool) throws {
        guard isInTransaction else { throw ConnectionError.TransactionLost }
        executed.append(commit ? "COMMIT" : "ROLLBACK")
        isInTransaction = false
    }
}

final class FakeManager: ConnectionManagerProtocol {
    static let info = ServerInfo(version: "9.7", latencyMs: 1.5)
    let failure: ConnectionError?
    let targets: [String]
    let server = FakeServer()

    init(failure: ConnectionError? = nil, targets: [String] = ["mysql", "tienda"]) {
        self.failure = failure
        self.targets = targets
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
        return targets
    }

    /// Simula una tabla de tres páginas cuya única celda dice qué se pidió. Las
    /// escrituras cambian una fila, o ninguna si mencionan `nadie`.
    func query(id: String, request: QueryRequest) async throws -> QueryPage {
        _ = try respond()
        let isWrite = request.text.hasPrefix("UPDATE") || request.text.hasPrefix("DELETE")
        let changesRows = isWrite && !request.text.contains("nadie")
        let started = try await server.run(request, changesRows: changesRows)
        if isWrite {
            return QueryPage(
                columns: [],
                rows: [],
                nextCursor: nil,
                affectedRows: changesRows ? 1 : 0,
                startedTransaction: started,
                editable: nil
            )
        }
        let page = request.cursor.flatMap(Int.init) ?? 0
        return QueryPage(
            columns: ["eco"],
            rows: [["\(request.target ?? "-"):\(request.text):\(page)"]],
            nextCursor: page < 2 ? String(page + 1) : nil,
            affectedRows: nil,
            startedTransaction: false,
            editable: nil
        )
    }

    func describe(id: String, target: String?) async throws -> [TableInfo] {
        _ = try respond()
        return [.orders]
    }

    func fullRow(id: String, request: RowRequest) async throws -> String {
        "\(request.query.cursor ?? "0"):\(request.index)"
    }

    func exportCsv(
        id: String,
        request: QueryRequest,
        columns: [String],
        path: String
    ) async throws -> ExportSummary {
        ExportSummary(rows: 3, isTruncated: false)
    }

    func hasOpenTransaction(id: String) async -> Bool {
        await server.isInTransaction
    }

    func endTransaction(id: String, commit: Bool) async throws {
        try await server.endTransaction(commit: commit)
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
        schema: nil,
        name: "pedidos",
        columns: ["id", "cliente", "total"].map {
            ColumnInfo(name: $0, dataType: "int", isPrimaryKey: $0 == "id", isNullable: false)
        },
        indexes: []
    )

    func renamed(_ name: String, schema: String? = nil) -> TableInfo {
        TableInfo(schema: schema, name: name, columns: columns, indexes: indexes)
    }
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
        manager: FakeManager = FakeManager(),
        idleClosures: AsyncStream<String> = AsyncStream { $0.finish() },
        credentials: MemoryCredentialStore = MemoryCredentialStore(),
        tabs: MemoryStore<WorkspaceRegistry.Saved> = MemoryStore(),
        history: MemoryStore<[HistoryEntry]> = MemoryStore()
    ) -> ConnectionLibrary {
        ConnectionLibrary(
            manager: manager,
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
