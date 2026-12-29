import Foundation

/// Crea los espacios de trabajo al mostrarlos y recuerda sus pestañas entre
/// arranques.
@MainActor
final class WorkspaceRegistry {
    typealias Saved = [String: SavedWorkspace]

    private var open: [UUID: Workspace] = [:]
    /// Nada hasta leer el archivo: guardar antes borraría lo que contiene.
    private var saved: Saved?
    private let store: any ValueStore<Saved>

    init(store: any ValueStore<Saved>) {
        self.store = store
    }

    func load() async throws {
        saved = try await store.load() ?? [:]
    }

    func workspace(for profile: ConnectionProfile, library: ConnectionLibrary) -> Workspace {
        if let workspace = open[profile.id] { return workspace }
        let workspace = Workspace(
            profile: profile,
            saved: saved?[profile.id.uuidString],
            library: library
        )
        open[profile.id] = workspace
        return workspace
    }

    func openWorkspace(_ id: UUID) -> Workspace? {
        open[id]
    }

    func update(_ profile: ConnectionProfile) {
        open[profile.id]?.update(profile)
    }

    func remove(_ id: UUID) async throws {
        open[id] = nil
        saved?[id.uuidString] = nil
        try await save()
    }

    /// Al cerrar la conexión, el servidor deshace lo pendiente.
    func connectionClosed(_ id: UUID) async {
        await open[id]?.refreshTransaction()
    }

    func hasOpenTransactions() async -> Bool {
        for workspace in open.values {
            await workspace.refreshTransaction()
        }
        return open.values.contains(where: \.isInTransaction)
    }

    var hasPendingEdits: Bool { open.values.contains(where: \.hasPendingEdits) }

    func save() async throws {
        guard var updated = saved else { return }
        for (id, workspace) in open {
            updated[id.uuidString] = workspace.saved
        }
        saved = updated
        try await store.save(updated)
    }
}
