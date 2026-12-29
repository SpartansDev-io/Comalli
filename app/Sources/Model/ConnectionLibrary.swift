import Foundation
import Observation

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
    private(set) var isLoaded = false
    var errorMessage: String?

    private var statuses: [UUID: ConnectionStatus] = [:]
    private let manager: any ConnectionManagerProtocol
    private let idleClosures: AsyncStream<String>
    private let profileStore: any ProfileStore
    private let credentialStore: any CredentialStore

    init(
        manager: any ConnectionManagerProtocol,
        idleClosures: AsyncStream<String>,
        profileStore: any ProfileStore,
        credentialStore: any CredentialStore
    ) {
        self.manager = manager
        self.idleClosures = idleClosures
        self.profileStore = profileStore
        self.credentialStore = credentialStore
    }

    var groups: [ProjectGroup] {
        Dictionary(grouping: profiles) { $0.project.trimmed }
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
}

// MARK: - Conexiones guardadas

extension ConnectionLibrary {
    func load() async {
        guard !isLoaded else { return }
        await reportingErrors {
            profiles = try await profileStore.load()
            isLoaded = true
        }
    }

    func password(for id: UUID) async throws -> String {
        try await credentialStore.password(for: id) ?? ""
    }

    func save(_ profile: ConnectionProfile, password: String) async throws {
        var updated = profiles.filter { $0.id != profile.id }
        updated.append(profile)
        try await credentialStore.setPassword(password.nilIfEmpty, for: profile.id)
        try await replaceProfiles(with: updated)
        await disconnect(profile.id)
    }

    func delete(_ id: UUID) async {
        await reportingErrors {
            try await replaceProfiles(with: profiles.filter { $0.id != id })
            await disconnect(id)
            try await credentialStore.setPassword(nil, for: id)
        }
    }

    private func replaceProfiles(with updated: [ConnectionProfile]) async throws {
        // Guardar sin haber leído el archivo borraría lo que contiene.
        guard isLoaded else { throw ProfileStoreError.notLoaded }
        try await profileStore.save(updated)
        profiles = updated
    }

    private func reportingErrors(_ operation: () async throws -> Void) async {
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

    func test(_ profile: ConnectionProfile, password: String) async throws -> ServerInfo {
        try await manager.testConnection(config: profile.coreConfig(password: password))
    }

    func observeIdleClosures() async {
        for await closedID in idleClosures {
            guard let id = UUID(uuidString: closedID) else { continue }
            statuses[id] = nil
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
