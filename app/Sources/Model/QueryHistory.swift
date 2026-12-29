import Foundation
import Observation

struct HistoryEntry: Codable, Identifiable, Equatable, Sendable {
    var id = UUID()
    let connectionID: UUID
    let text: String
    let target: String?
    var date = Date.now
    var isFavorite = false
}

/// Consultas ejecutadas, de la más reciente a la más antigua, sin resultados.
@MainActor
@Observable
final class QueryHistory {
    /// Las favoritas no cuentan para el límite.
    static let limit = 500

    private(set) var entries: [HistoryEntry] = []
    private(set) var isLoaded = false
    private let store: any ValueStore<[HistoryEntry]>

    init(store: any ValueStore<[HistoryEntry]>) {
        self.store = store
    }

    func load() async throws {
        entries = try await store.load() ?? []
        isLoaded = true
    }

    /// Guardar sin haber leído el archivo borraría lo que contiene.
    func save() async throws {
        guard isLoaded else { return }
        try await store.save(entries)
    }

    func entries(
        of connection: UUID,
        matching search: String,
        onlyFavorites: Bool
    ) -> [HistoryEntry] {
        entries.filter { entry in
            entry.connectionID == connection
                && (entry.isFavorite || !onlyFavorites)
                && (search.isEmpty || entry.text.localizedCaseInsensitiveContains(search))
        }
    }

    /// Repetir una consulta la sube al principio en lugar de duplicarla.
    func record(_ text: String, target: String?, connection: UUID) {
        let text = text.trimmed
        guard !text.isEmpty else { return }
        var entry = HistoryEntry(connectionID: connection, text: text, target: target)
        let previous = entries.firstIndex {
            $0.connectionID == connection && $0.text == text && $0.target == target
        }
        if let previous {
            entry.isFavorite = entries.remove(at: previous).isFavorite
        }
        entries.insert(entry, at: 0)
        dropOldest()
    }

    func toggleFavorite(_ id: UUID) {
        guard let index = entries.firstIndex(where: { $0.id == id }) else { return }
        entries[index].isFavorite.toggle()
    }

    func remove(_ id: UUID) {
        entries.removeAll { $0.id == id }
    }

    func clear(connection: UUID) {
        entries.removeAll { $0.connectionID == connection && !$0.isFavorite }
    }

    func removeAll(of connection: UUID) {
        entries.removeAll { $0.connectionID == connection }
    }

    private func dropOldest() {
        guard entries.count(where: { !$0.isFavorite }) > Self.limit,
              let oldest = entries.lastIndex(where: { !$0.isFavorite })
        else { return }
        entries.remove(at: oldest)
    }
}
