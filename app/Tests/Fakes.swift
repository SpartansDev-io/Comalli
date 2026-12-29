import Foundation
@testable import Comalli

/// Servidor de mentira que recuerda lo ejecutado y si hay una transacción.
actor FakeServer {
    private(set) var executed: [String] = []
    private(set) var isInTransaction = false
    /// Sustituye a las bases con que se creó el servidor.
    private(set) var targets: [String]?

    func replaceTargets(_ targets: [String]) {
        self.targets = targets
    }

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

    func record(_ change: String) {
        executed.append(change)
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
    let purgeFailure: ConnectionError?
    let targetsFailure: ConnectionError?
    let server = FakeServer()

    init(
        failure: ConnectionError? = nil,
        targets: [String] = ["mysql", "tienda"],
        purgeFailure: ConnectionError? = nil,
        targetsFailure: ConnectionError? = nil
    ) {
        self.failure = failure
        self.targets = targets
        self.purgeFailure = purgeFailure
        self.targetsFailure = targetsFailure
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
        if let targetsFailure { throw targetsFailure }
        return await server.targets ?? targets
    }

    /// Simula una tabla de tres páginas cuya única celda dice qué se pidió. Las
    /// escrituras cambian una fila, o ninguna si mencionan `nadie`.
    func query(id: String, request: QueryRequest) async throws -> QueryPage {
        _ = try respond()
        let isWrite = request.text.hasPrefix("UPDATE") || request.text.hasPrefix("DELETE")
            || request.text.hasPrefix("INSERT") || request.text.contains("One(")
        let changesRows = isWrite && !request.text.contains("nadie")
        let started = try await server.run(request, changesRows: changesRows)
        if isWrite {
            return QueryPage(
                columns: [],
                rows: [],
                nextCursor: nil,
                affectedRows: changesRows ? 1 : 0,
                startedTransaction: started,
                editable: nil,
                rowIds: [],
                summary: request.text.hasPrefix("db.") ? "hecho" : nil
            )
        }
        let page = request.cursor.flatMap(Int.init) ?? 0
        return QueryPage(
            columns: ["eco", "id", "cliente", "foto"],
            rows: ["7", "8"].map { ["\(request.target ?? "-"):\(request.text):\(page)", $0, "ana", nil] },
            nextCursor: page < 2 ? String(page + 1) : nil,
            affectedRows: nil,
            startedTransaction: false,
            editable: .orders,
            rowIds: ["a", "b"],
            source: request.text.contains("aggregate") ? nil : request.target
        )
    }

    func describe(id: String, target: String?) async throws -> [TableInfo] {
        _ = try respond()
        return [.orders]
    }

    func fullRow(id: String, request: RowRequest) async throws -> RowDocument {
        RowDocument(
            text: #"{"id": 7, "cliente": "ana", "fila": "\#(request.query.cursor ?? "0"):\#(request.index)"}"#,
            format: .json,
            isEditable: true
        )
    }

    /// Como en el núcleo, un cambio sobre algo distinto a lo guardado se rechaza.
    func saveCells(id: String, change: RowChange) async throws {
        guard !change.cells.contains(where: { $0.value == "nadie" }) else { throw ConnectionError.RowChanged }
        let cells = change.cells.map { "\($0.column)=\($0.value ?? "NULL")" }
        await server.record("\(change.rowId):\(cells.joined(separator: ","))")
    }

    func saveDocument(id: String, change: DocumentChange) async throws {
        await server.record("\(change.rowId):\(change.edited)")
    }

    func insert(id: String, request: InsertRequest) async throws {
        await server.record("INSERT \(request.text)")
    }

    func delete(id: String, request: DeleteRequest) async throws {
        await server.record("DELETE \(request.rowIds.joined(separator: ","))")
    }

    func countKeys(id: String) async throws -> UInt64 {
        42
    }

    func purge(id: String, request: PurgeRequest) async throws -> UInt64 {
        if let purgeFailure { throw purgeFailure }
        await server.record("PURGE \(request.pattern ?? "todo")")
        return 42
    }

    func structure(id: String, table: TablePath) async throws -> TableStructure {
        .orders
    }

    func objects(id: String, target: String?) async throws -> [DatabaseObject] {
        [.procedure]
    }

    func definition(id: String, target: String?, object: DatabaseObject) async throws -> String {
        "CREATE PROCEDURE cierre() SELECT 1"
    }

    func alter(id: String, request: AlterRequest) async throws {
        for statement in request.statements {
            await server.record(statement)
        }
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

extension EditableTable {
    static let orders = EditableTable(
        database: "tienda",
        schema: nil,
        name: "pedidos",
        columns: ["eco", "id", "cliente", "foto"].map {
            EditableColumn(name: $0, isPrimaryKey: $0 == "id", isBinary: $0 == "foto", isJson: false)
        }
    )
}

extension TableInfo {
    static let orders = TableInfo(
        schema: nil,
        name: "pedidos",
        columns: ["id", "cliente", "total"].map {
            ColumnInfo(
                name: $0,
                dataType: "int",
                isPrimaryKey: $0 == "id",
                isNullable: false,
                reference: $0 == "cliente" ? .clients : nil
            )
        },
        indexes: []
    )

    func renamed(_ name: String, schema: String? = nil) -> TableInfo {
        TableInfo(schema: schema, name: name, columns: columns, indexes: indexes)
    }
}

extension ColumnReference {
    static let clients = ColumnReference(database: "ventas", schema: nil, table: "clientes", column: "nombre")
}

extension DatabaseObject {
    static let procedure = DatabaseObject(
        kind: .procedure, schema: nil, name: "cierre", table: nil, arguments: nil
    )
}

extension TableStructure {
    static let orders = TableStructure(
        columns: [
            ColumnDefinition(
                name: "id", dataType: "int", isNullable: false, defaultValue: nil, extra: "AUTO_INCREMENT"
            ),
            ColumnDefinition(name: "nota", dataType: "text", isNullable: true, defaultValue: nil, extra: "")
        ],
        indexes: [
            IndexDefinition(name: "i", columns: ["nota"], isUnique: false, isPrimary: false, isConstraint: false)
        ],
        foreignKeys: [],
        definition: nil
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
        manager: FakeManager = FakeManager(),
        idleClosures: AsyncStream<String> = AsyncStream { $0.finish() },
        projects: MemoryStore<[String]> = MemoryStore(),
        credentials: MemoryCredentialStore = MemoryCredentialStore(),
        tabs: MemoryStore<WorkspaceRegistry.Saved> = MemoryStore(),
        history: MemoryStore<[HistoryEntry]> = MemoryStore()
    ) -> ConnectionLibrary {
        ConnectionLibrary(
            manager: manager,
            idleClosures: idleClosures,
            profileStore: profiles,
            projectStore: projects,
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
