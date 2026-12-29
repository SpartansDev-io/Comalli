import Foundation
import Observation

struct ConnectionFailure: LocalizedError {
    let reason: String
    var errorDescription: String? { reason }
}

/// Estado de la app: conexiones guardadas y situación de cada una.
@MainActor
@Observable
final class ConnectionLibrary {
    struct ProjectGroup: Identifiable {
        let name: String
        let profiles: [ConnectionProfile]
        var id: String { name }
    }

    private(set) var profiles: [ConnectionProfile] = []
    /// Creados a mano; los demás salen de las conexiones.
    private(set) var createdProjects: [String] = []
    private(set) var isLoaded = false
    var errorMessage: String?
    /// El que se ve, al que se aplican los menús.
    weak var visibleWorkspace: Workspace?

    private var statuses: [UUID: ConnectionStatus] = [:]
    let history: QueryHistory
    private let workspaces: WorkspaceRegistry
    private let manager: any ConnectionManagerProtocol
    private let idleClosures: AsyncStream<String>
    private let profileStore: any ValueStore<[ConnectionProfile]>
    private let projectStore: any ValueStore<[String]>
    private let credentialStore: any CredentialStore

    init(
        manager: any ConnectionManagerProtocol,
        idleClosures: AsyncStream<String>,
        profileStore: any ValueStore<[ConnectionProfile]>,
        projectStore: any ValueStore<[String]>,
        credentialStore: any CredentialStore,
        workspaces: WorkspaceRegistry,
        history: QueryHistory
    ) {
        self.manager = manager
        self.idleClosures = idleClosures
        self.profileStore = profileStore
        self.projectStore = projectStore
        self.credentialStore = credentialStore
        self.workspaces = workspaces
        self.history = history
    }

    func groups(matching search: String = "") -> [ProjectGroup] {
        let term = search.trimmed
        let visible = term.isEmpty ? profiles : profiles.filter { profile in
            profile.matches(term) || !databases(of: profile, matching: term).isEmpty
        }
        var members = Dictionary(grouping: visible) { $0.project.trimmed }
        for project in projects where project.localizedCaseInsensitiveContains(term) || term.isEmpty {
            members[project] = members[project] ?? []
        }
        return members
            .map { project, members in
                ProjectGroup(name: project, profiles: members.sorted { $0.name < $1.name })
            }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    func profile(id: UUID?) -> ConnectionProfile? {
        profiles.first { $0.id == id }
    }

    func status(of id: UUID) -> ConnectionStatus {
        statuses[id] ?? .inactive
    }

    /// Solo busca en las conexiones que ya leyeron sus bases.
    func databases(of profile: ConnectionProfile, matching search: String) -> [DatabaseNode] {
        workspaces.openWorkspace(profile.id)?.databases(matching: search) ?? []
    }

    func workspace(for profile: ConnectionProfile) -> Workspace {
        workspaces.workspace(for: profile, library: self)
    }
}

// MARK: - Conexiones guardadas

extension ConnectionLibrary {
    func load() async {
        guard !isLoaded else { return }
        // Antes que las conexiones: al mostrarlas ya deben estar sus pestañas.
        await reportingErrors { try await workspaces.load() }
        await reportingErrors { try await history.load() }
        await reportingErrors {
            createdProjects = try await projectStore.load() ?? []
            profiles = try await profileStore.load() ?? []
            isLoaded = true
        }
    }

    func hasOpenTransactions() async -> Bool {
        await workspaces.hasOpenTransactions()
    }

    var hasPendingEdits: Bool { workspaces.hasPendingEdits }

    func saveWorkspaces() async {
        await reportingErrors { try await workspaces.save() }
    }

    func saveHistory() async {
        await reportingErrors { try await history.save() }
    }

    func password(for id: UUID) async throws -> String {
        try await credentialStore.password(for: id) ?? ""
    }

    /// Omite las que no se puedan leer, por ejemplo si se niega el permiso.
    func savedPasswords() async -> [UUID: String] {
        var passwords: [UUID: String] = [:]
        for id in profiles.map(\.id) {
            passwords[id] = try? await credentialStore.password(for: id)
        }
        return passwords
    }

    func save(_ profile: ConnectionProfile, password: String) async throws {
        var updated = profiles.filter { $0.id != profile.id }
        updated.append(profile)
        try await credentialStore.setPassword(password.nilIfEmpty, for: profile.id)
        try await replaceProfiles(with: updated)
        workspaces.update(profile)
        await disconnect(profile.id)
    }

    func duplicate(_ profile: ConnectionProfile) async {
        await reportingErrors {
            var copy = profile
            copy.id = UUID()
            copy.name += " (copia)"
            try await save(copy, password: try await password(for: profile.id))
        }
    }

    /// Añade las que falten y respeta las que ya existen. Devuelve cuántas añadió.
    func importProfiles(_ imported: [ConnectionProfile]) async throws -> Int {
        var known = Set(profiles.map(\.id))
        let new = imported.filter { known.insert($0.id).inserted }
        try await replaceProfiles(with: profiles + new)
        return new.count
    }

    func delete(_ id: UUID) async {
        await reportingErrors {
            try await replaceProfiles(with: profiles.filter { $0.id != id })
            await disconnect(id)
            try await credentialStore.setPassword(nil, for: id)
            history.removeAll(of: id)
            try await workspaces.remove(id)
        }
    }

    func replaceProfiles(with updated: [ConnectionProfile]) async throws {
        // Guardar sin haber leído el archivo borraría lo que contiene.
        guard isLoaded else { throw ValueStoreError.notLoaded }
        try await profileStore.save(updated)
        profiles = updated
    }

    func replaceProjects(with updated: [String]) async throws {
        guard isLoaded else { throw ValueStoreError.notLoaded }
        try await projectStore.save(updated)
        createdProjects = updated
    }

    func reportingErrors(_ operation: () async throws -> Void) async {
        do {
            try await operation()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - Conexiones activas

extension ConnectionLibrary {
    func connect(_ profile: ConnectionProfile) async {
        guard status(of: profile.id) != .connecting else { return }
        await updateStatus(of: profile.id) {
            let password = try await credentialStore.password(for: profile.id)
            return try await manager.connect(
                id: profile.id.uuidString,
                config: profile.coreConfig(password: password)
            )
        }
    }

    func disconnect(_ id: UUID) async {
        await manager.disconnect(id: id.uuidString)
        statuses[id] = nil
        await workspaces.connectionClosed(id)
    }

    func refreshLatency(of id: UUID) async {
        guard case .connected(let info) = status(of: id) else { return }
        do {
            let latency = try await manager.ping(id: id.uuidString)
            statuses[id] = .connected(ServerInfo(version: info.version, latencyMs: latency))
        } catch {
            statuses[id] = .failed(error.localizedDescription)
        }
    }

    func targets(of profile: ConnectionProfile) async throws -> [String] {
        try await withConnection(to: profile) {
            try await manager.listTargets(id: profile.id.uuidString)
        }
    }

    func describe(_ target: String, on profile: ConnectionProfile) async throws -> [TableInfo] {
        try await withConnection(to: profile) {
            try await manager.describe(id: profile.id.uuidString, target: target)
        }
    }

    func fullRow(_ request: RowRequest, on profile: ConnectionProfile) async throws -> RowDocument {
        try await withConnection(to: profile) {
            try await manager.fullRow(id: profile.id.uuidString, request: request)
        }
    }

    func insert(_ request: InsertRequest, on profile: ConnectionProfile) async throws {
        try await withConnection(to: profile) {
            try await manager.insert(id: profile.id.uuidString, request: request)
        }
    }

    func delete(_ request: DeleteRequest, on profile: ConnectionProfile) async throws {
        try await withConnection(to: profile) {
            try await manager.delete(id: profile.id.uuidString, request: request)
        }
    }

    func countKeys(on profile: ConnectionProfile) async throws -> UInt64 {
        try await withConnection(to: profile) {
            try await manager.countKeys(id: profile.id.uuidString)
        }
    }

    func purge(_ request: PurgeRequest, on profile: ConnectionProfile) async throws -> UInt64 {
        try await withConnection(to: profile) {
            try await manager.purge(id: profile.id.uuidString, request: request)
        }
    }

    func structure(of table: TablePath, on profile: ConnectionProfile) async throws -> TableStructure {
        try await withConnection(to: profile) {
            try await manager.structure(id: profile.id.uuidString, table: table)
        }
    }

    func objects(in database: String, on profile: ConnectionProfile) async throws -> [DatabaseObject] {
        try await withConnection(to: profile) {
            try await manager.objects(id: profile.id.uuidString, target: database)
        }
    }

    func definition(
        of object: DatabaseObject,
        in database: String,
        on profile: ConnectionProfile
    ) async throws -> String {
        try await withConnection(to: profile) {
            try await manager.definition(id: profile.id.uuidString, target: database, object: object)
        }
    }

    func alter(_ request: AlterRequest, on profile: ConnectionProfile) async throws {
        try await withConnection(to: profile) {
            try await manager.alter(id: profile.id.uuidString, request: request)
        }
    }

    func save(_ change: RowChange, on profile: ConnectionProfile) async throws {
        try await withConnection(to: profile) {
            try await manager.saveCells(id: profile.id.uuidString, change: change)
        }
    }

    func save(_ change: DocumentChange, on profile: ConnectionProfile) async throws {
        try await withConnection(to: profile) {
            try await manager.saveDocument(id: profile.id.uuidString, change: change)
        }
    }

    func exportCSV(
        _ request: QueryRequest,
        columns: [String],
        to file: URL,
        on profile: ConnectionProfile
    ) async throws -> ExportSummary {
        try await withConnection(to: profile) {
            try await manager.exportCsv(
                id: profile.id.uuidString,
                request: request,
                columns: columns,
                path: file.path
            )
        }
    }

    func hasOpenTransaction(_ profile: ConnectionProfile) async -> Bool {
        await manager.hasOpenTransaction(id: profile.id.uuidString)
    }

    func endTransaction(_ profile: ConnectionProfile, commit: Bool) async throws {
        try await manager.endTransaction(id: profile.id.uuidString, commit: commit)
    }

    func cancelQuery(id: String) {
        manager.cancelQuery(queryId: id)
    }

    func query(_ request: QueryRequest, on profile: ConnectionProfile) async throws -> QueryPage {
        try await withConnection(to: profile) {
            try await manager.query(id: profile.id.uuidString, request: request)
        }
    }

    /// Abre la conexión si hace falta, por ejemplo tras un cierre por inactividad.
    private func withConnection<Value: Sendable>(
        to profile: ConnectionProfile,
        operation: () async throws -> Value
    ) async throws -> Value {
        if !status(of: profile.id).isConnected {
            await connect(profile)
        }
        if case .failed(let reason) = status(of: profile.id) {
            throw ConnectionFailure(reason: reason)
        }
        do {
            return try await operation()
        } catch let error as ConnectionError where error.meansConnectionLost {
            statuses[profile.id] = .failed(error.localizedDescription)
            throw error
        }
    }

    func test(_ profile: ConnectionProfile, password: String) async throws -> ServerInfo {
        try await manager.testConnection(config: profile.coreConfig(password: password))
    }

    func observeIdleClosures() async {
        for await closedID in idleClosures {
            guard let id = UUID(uuidString: closedID) else { continue }
            statuses[id] = nil
            await workspaces.connectionClosed(id)
        }
    }

    private func updateStatus(
        of id: UUID,
        connecting: () async throws -> ServerInfo
    ) async {
        statuses[id] = .connecting
        do {
            statuses[id] = .connected(try await connecting())
        } catch {
            statuses[id] = .failed(error.localizedDescription)
        }
    }
}
